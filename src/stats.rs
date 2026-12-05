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
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub cpu: f32,
    pub gpu: Option<f32>,
    pub ram: f32,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}

pub fn spawn(out: Arc<Mutex<Stats>>, want: Arc<AtomicBool>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut cpu_prev = cpu_times();
        let mut net_prev = (net_bytes(), Instant::now());
        let gpu = Gpu::open();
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
                (Some((i0, t0)), Some((i1, t1))) if t1 > t0 => (1.0 - (i1 - i0) as f64 / (t1 - t0) as f64).clamp(0.0, 1.0) as f32,
                _ => 0.0,
            };
            cpu_prev = cpu_now;
            let (bytes, at) = (net_bytes(), Instant::now());
            let secs = at.duration_since(net_prev.1).as_secs_f64().max(0.1);
            let (down, up) = match (net_prev.0, bytes) {
                (Some((d0, u0)), Some((d1, u1))) => (d1.saturating_sub(d0) as f64 / secs, u1.saturating_sub(u0) as f64 / secs),
                _ => (0.0, 0.0),
            };
            net_prev = (bytes, at);
            *out.lock().unwrap() = Stats { cpu, gpu: gpu.as_ref().and_then(Gpu::read), ram: memory_load(), down, up };
            ctx.request_repaint();
        }
    });
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// (idle, total) CPU time since boot.
fn cpu_times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    // Kernel time includes idle time.
    Some((ft(idle), ft(kernel) + ft(user)))
}

fn memory_load() -> f32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { m.dwMemoryLoad as f32 / 100.0 } else { 0.0 }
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
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Gpu {
    fn open() -> Option<Self> {
        unsafe {
            let mut q = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut q) != 0 {
                return None;
            }
            let mut c = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(q, windows::core::w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"), 0, &mut c) != 0 {
                return None;
            }
            PdhCollectQueryData(q);
            Some(Gpu { query: q, counter: c })
        }
    }

    fn read(&self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if r != PDH_MORE_DATA || size == 0 {
                return Some(0.0);
            }
            let mut buf = vec![0u8; size as usize];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            let list = std::slice::from_raw_parts(items, count as usize);
            let total: f64 = list.iter().map(|i| i.FmtValue.Anonymous.doubleValue).sum();
            Some((total / 100.0).clamp(0.0, 1.0) as f32)
        }
    }
}

/// "0 B/s", "12 KB/s", "3.4 MB/s".
pub fn rate(bps: f64) -> String {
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
