//! System stats for the Widgets tab: CPU, GPU and memory load, and network
//! speed. Sampled once a second on a background thread while wanted.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub cpu: f32,
    pub gpu: Option<f32>,
    /// °C, when the PC reports them.
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub ram: f32,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}

pub fn spawn(out: Arc<Mutex<Stats>>, want: Arc<AtomicBool>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut cpu_prev = cpu_times();
        let mut net_prev = (net_bytes(), Instant::now());
        let gpu = Counter::open(&windows::core::HSTRING::from(
            r"\GPU Engine(*engtype_3D)\Utilization Percentage",
        ));
        let thermal = Counter::open(&windows::core::HSTRING::from(
            r"\Thermal Zone Information(*)\High Precision Temperature",
        ));
        let nvml = Nvml::open();
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            if !want.load(Ordering::Relaxed) {
                // Keep the baselines fresh so the first reading after a pause is right.
                cpu_prev = cpu_times();
                net_prev = (net_bytes(), Instant::now());
                continue;
            }
            let cpu_now = cpu_times();
            let cpu = match (cpu_prev, cpu_now) {
                (Some((i0, t0)), Some((i1, t1))) if t1 > t0 => {
                    (1.0 - (i1 - i0) as f64 / (t1 - t0) as f64).clamp(0.0, 1.0) as f32
                }
                _ => 0.0,
            };
            cpu_prev = cpu_now;
            let (bytes, at) = (net_bytes(), Instant::now());
            let secs = at.duration_since(net_prev.1).as_secs_f64().max(0.1);
            let (down, up) = match (net_prev.0, bytes) {
                (Some((d0, u0)), Some((d1, u1))) => (
                    d1.saturating_sub(d0) as f64 / secs,
                    u1.saturating_sub(u0) as f64 / secs,
                ),
                _ => (0.0, 0.0),
            };
            net_prev = (bytes, at);
            *out.lock().unwrap() = Stats {
                cpu,
                gpu: gpu.as_ref().and_then(gpu_use),
                cpu_temp: thermal.as_ref().and_then(cpu_temp),
                gpu_temp: nvml.as_ref().and_then(Nvml::read),
                ram: memory_load(),
                down,
                up,
            };
            ctx.request_repaint();
        }
    });
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// (idle, total) CPU time since boot.
fn cpu_times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    // Kernel time includes idle time.
    Some((ft(idle), ft(kernel) + ft(user)))
}

fn memory_load() -> f32 {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
        m.dwMemoryLoad as f32 / 100.0
    } else {
        0.0
    }
}

/// Total bytes received and sent on physical network adapters that are up.
fn net_bytes() -> Option<(u64, u64)> {
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        GetIfTable2(&mut table).ok().ok()?;
        let t = &*table;
        let rows = std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize);
        let (mut down, mut up) = (0u64, 0u64);
        for r in rows {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let hardware = flags & 1 != 0;
            let filter = flags & 2 != 0;
            if hardware && !filter && r.OperStatus == IfOperStatusUp {
                down += r.InOctets;
                up += r.OutOctets;
            }
        }
        FreeMibTable(table as *const _);
        Some((down, up))
    }
}

/// GPU load from the "GPU Engine" performance counters (the same ones Task Manager uses).
/// One PDH counter, possibly with many instances (GPU engines, thermal zones).
struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Counter {
    fn open(path: &windows::core::HSTRING) -> Option<Self> {
        unsafe {
            let mut q = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut q) != 0 {
                return None;
            }
            let mut c = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(q, path, 0, &mut c) != 0 {
                return None;
            }
            PdhCollectQueryData(q);
            Some(Counter {
                query: q,
                counter: c,
            })
        }
    }

    /// Every instance's value now (an empty list when there are none).
    fn values(&self) -> Option<Vec<f64>> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                None,
            );
            if r != PDH_MORE_DATA || size == 0 {
                return Some(Vec::new());
            }
            let mut buf = vec![0u8; size as usize];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            ) != 0
            {
                return None;
            }
            Some(
                std::slice::from_raw_parts(items, count as usize)
                    .iter()
                    .map(|i| i.FmtValue.Anonymous.doubleValue)
                    .collect(),
            )
        }
    }
}

/// GPU 3D engine use, 0..1, summed over processes.
fn gpu_use(c: &Counter) -> Option<f32> {
    Some((c.values()?.iter().sum::<f64>() / 100.0).clamp(0.0, 1.0) as f32)
}

/// The warmest ACPI thermal zone in °C (the counter is in tenths of a kelvin).
/// Many PCs report only a board zone near the CPU; some report none.
fn cpu_temp(c: &Counter) -> Option<f32> {
    let k = c.values()?.into_iter().reduce(f64::max)?;
    Some((k / 10.0 - 273.15) as f32).filter(|t| (1.0..130.0).contains(t))
}

/// NVIDIA's management library, when the driver installed it: the first GPU's temperature.
struct Nvml {
    temp: unsafe extern "C" fn(*mut core::ffi::c_void, u32, *mut u32) -> i32,
    device: *mut core::ffi::c_void,
}

impl Nvml {
    fn open() -> Option<Self> {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        unsafe {
            let lib = LoadLibraryW(windows::core::w!("nvml.dll")).ok()?;
            let init: unsafe extern "C" fn() -> i32 =
                std::mem::transmute(GetProcAddress(lib, windows::core::s!("nvmlInit_v2"))?);
            let handle: unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32 =
                std::mem::transmute(GetProcAddress(
                    lib,
                    windows::core::s!("nvmlDeviceGetHandleByIndex_v2"),
                )?);
            let temp = std::mem::transmute(GetProcAddress(
                lib,
                windows::core::s!("nvmlDeviceGetTemperature"),
            )?);
            if init() != 0 {
                return None;
            }
            let mut device = std::ptr::null_mut();
            (handle(0, &mut device) == 0).then_some(Nvml { temp, device })
        }
    }

    fn read(&self) -> Option<f32> {
        let mut t = 0u32;
        // Sensor 0 is the GPU die.
        (unsafe { (self.temp)(self.device, 0, &mut t) } == 0).then_some(t as f32)
    }
}

/// Settings → Widgets → Network speed in megabits (Mbps) instead of megabytes.
pub static IN_BITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// "0 B/s", "12 KB/s", "3.4 MB/s"; or "96 kbps", "27 Mbps" when set to bits.
pub fn rate(bps: f64) -> String {
    if IN_BITS.load(std::sync::atomic::Ordering::Relaxed) {
        let b = bps * 8.0;
        return if b < 1000.0 {
            format!("{b:.0} bps")
        } else if b < 1_000_000.0 {
            format!("{:.0} kbps", b / 1000.0)
        } else {
            format!("{:.1} Mbps", b / 1_000_000.0)
        };
    }
    if bps < 1000.0 {
        format!("{:.0} B/s", bps)
    } else if bps < 1_000_000.0 {
        format!("{:.0} KB/s", bps / 1000.0)
    } else {
        format!("{:.1} MB/s", bps / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rates() {
        assert_eq!(super::rate(0.0), "0 B/s");
        assert_eq!(super::rate(12_400.0), "12 KB/s");
        assert_eq!(super::rate(3_400_000.0), "3.4 MB/s");
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "reads this PC"]
    fn temperatures() {
        let thermal = super::Counter::open(&windows::core::HSTRING::from(
            r"\Thermal Zone Information(*)\High Precision Temperature",
        ));
        std::thread::sleep(std::time::Duration::from_millis(300));
        eprintln!(
            "cpu {:?} gpu {:?}",
            thermal.as_ref().and_then(super::cpu_temp),
            super::Nvml::open().as_ref().and_then(super::Nvml::read)
        );
    }
}
