//! The Controls tab's hardware: screen brightness, Wi-Fi and Bluetooth radios,
//! Night light, Focus (do not disturb), battery and the Windows power mode. Slow calls run on a
//! worker thread; the UI reads a shared snapshot.

use std::os::windows::process::CommandExt;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::core::GUID;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PowerMode {
    Battery,
    Balanced,
    Performance,
}

impl PowerMode {
    pub const ALL: [PowerMode; 3] = [
        PowerMode::Battery,
        PowerMode::Balanced,
        PowerMode::Performance,
    ];
    pub fn label(self) -> &'static str {
        match self {
            PowerMode::Battery => "Battery",
            PowerMode::Balanced => "Balanced",
            PowerMode::Performance => "Performance",
        }
    }
    fn guid(self) -> GUID {
        match self {
            PowerMode::Battery => GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
            PowerMode::Balanced => GUID::zeroed(),
            PowerMode::Performance => GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
        }
    }
}

#[derive(Clone, Default)]
pub struct HwState {
    /// 0..100, or None when the screen's brightness can't be read.
    pub brightness: Option<f32>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub power_mode: Option<PowerMode>,
    pub night_light: Option<bool>,
    pub focus: Option<bool>,
}

#[derive(Clone, Copy, Default)]
pub struct Battery {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
    /// Windows' estimate of the time left on battery, when it has one.
    pub secs_left: Option<u32>,
}

pub enum HwCmd {
    Brightness(f32),
    Wifi(bool),
    Bluetooth(bool),
    PowerMode(PowerMode),
    NightLight(bool),
    Focus(bool),
}

pub struct Hw {
    pub state: Arc<Mutex<HwState>>,
    tx: Sender<HwCmd>,
}

impl Hw {
    pub fn start(ctx: egui::Context) -> Self {
        let state: Arc<Mutex<HwState>> = Default::default();
        let (tx, rx) = channel();
        let s = state.clone();
        std::thread::spawn(move || worker(s, rx, ctx));
        Self { state, tx }
    }
    pub fn send(&self, cmd: HwCmd) {
        let _ = self.tx.send(cmd);
    }
    pub fn snapshot(&self) -> HwState {
        self.state.lock().unwrap().clone()
    }
}

pub fn battery() -> Battery {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err()
        || s.BatteryFlag == 128
        || s.BatteryLifePercent == 255
    {
        return Battery::default();
    }
    Battery {
        present: true,
        percent: s.BatteryLifePercent.min(100),
        charging: s.ACLineStatus == 1,
        secs_left: (s.BatteryLifeTime != u32::MAX && s.ACLineStatus != 1)
            .then_some(s.BatteryLifeTime),
    }
}

fn worker(state: Arc<Mutex<HwState>>, rx: Receiver<HwCmd>, ctx: egui::Context) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let _ = Radio::RequestAccessAsync().and_then(|op| op.join());
    let mut screen = Screen::detect();
    let refresh = |state: &Arc<Mutex<HwState>>, screen: &mut Screen| {
        let radios = radios();
        let mut s = state.lock().unwrap();
        s.brightness = screen.get();
        s.wifi = radio_on(&radios, RadioKind::WiFi);
        s.bluetooth = radio_on(&radios, RadioKind::Bluetooth);
        s.power_mode = power_mode();
        s.night_light = night_light::get();
        s.focus = focus::get();
        ctx.request_repaint();
    };
    refresh(&state, &mut screen);
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(HwCmd::Brightness(mut v)) => {
                // Only the latest of a burst of slider moves matters.
                while let Ok(HwCmd::Brightness(n)) = rx.try_recv() {
                    v = n;
                }
                screen.set(v);
                state.lock().unwrap().brightness = Some(v);
            }
            Ok(HwCmd::Wifi(on)) => set_radio(RadioKind::WiFi, on),
            Ok(HwCmd::Bluetooth(on)) => set_radio(RadioKind::Bluetooth, on),
            Ok(HwCmd::PowerMode(m)) => set_power_mode(m),
            Ok(HwCmd::NightLight(on)) => night_light::set(on),
            Ok(HwCmd::Focus(on)) => focus::set(on),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                night_light::restore();
                return;
            }
        }
        refresh(&state, &mut screen);
    }
}

// ---------- brightness ----------

/// How this PC's main screen takes brightness changes.
enum Screen {
    /// An external monitor over DDC/CI.
    Ddc,
    /// A laptop panel through WMI (driven by PowerShell, which ships with Windows).
    Wmi,
    None,
}

impl Screen {
    fn detect() -> Self {
        if ddc(None).is_some() {
            Screen::Ddc
        } else if wmi_get().is_some() {
            Screen::Wmi
        } else {
            Screen::None
        }
    }
    fn get(&mut self) -> Option<f32> {
        match self {
            Screen::Ddc => ddc(None),
            Screen::Wmi => wmi_get(),
            Screen::None => None,
        }
    }
    fn set(&mut self, v: f32) {
        match self {
            Screen::Ddc => {
                ddc(Some(v));
            }
            Screen::Wmi => wmi_set(v),
            Screen::None => {}
        }
    }
}

/// Read (or, with `set`, write) the primary monitor's brightness over DDC/CI.
fn ddc(set: Option<f32>) -> Option<f32> {
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
    };
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut n = 0u32;
        GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut n).ok()?;
        if n == 0 {
            return None;
        }
        let mut list = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(mon, &mut list).ok()?;
        let h = list[0].hPhysicalMonitor;
        let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
        let ok = GetMonitorBrightness(h, &mut lo, &mut cur, &mut hi) != 0 && hi > lo;
        let mut out = ok.then(|| (cur - lo) as f32 / (hi - lo) as f32 * 100.0);
        if let (true, Some(v)) = (ok, set) {
            let raw = lo + ((v / 100.0) * (hi - lo) as f32).round() as u32;
            if SetMonitorBrightness(h, raw) != 0 {
                out = Some(v);
            }
        }
        let _ = DestroyPhysicalMonitors(&list);
        out
    }
}

fn powershell(script: &str) -> Option<String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn wmi_get() -> Option<f32> {
    powershell("(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness")?
        .parse()
        .ok()
}

fn wmi_set(v: f32) {
    let v = v.round().clamp(0.0, 100.0) as u32;
    powershell(&format!(
        "Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | Select-Object -First 1 | \
         Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=1;Brightness={v}}} | Out-Null"
    ));
}

// ---------- radios ----------

fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync()
        .and_then(|op| op.join())
        .map(|list| list.into_iter().collect())
        .unwrap_or_default()
}

fn radio_on(list: &[Radio], kind: RadioKind) -> Option<bool> {
    let r = list.iter().find(|r| r.Kind().ok() == Some(kind))?;
    Some(r.State().ok()? == RadioState::On)
}

fn set_radio(kind: RadioKind, on: bool) {
    if let Some(r) = radios().into_iter().find(|r| r.Kind().ok() == Some(kind)) {
        let _ = r
            .SetStateAsync(if on { RadioState::On } else { RadioState::Off })
            .and_then(|op| op.join());
    }
}

// ---------- power mode ----------

type GetOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
type SetOverlay = unsafe extern "system" fn(GUID) -> u32;

fn powrprof(name: windows::core::PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let lib = LoadLibraryW(windows::core::w!("powrprof.dll")).ok()?;
        GetProcAddress(lib, name)
    }
}

fn power_mode() -> Option<PowerMode> {
    let f = powrprof(windows::core::s!("PowerGetEffectiveOverlayScheme"))?;
    let get: GetOverlay = unsafe { std::mem::transmute(f) };
    let mut g = GUID::zeroed();
    if unsafe { get(&mut g) } != 0 {
        return None;
    }
    PowerMode::ALL
        .into_iter()
        .find(|m| m.guid() == g)
        .or(Some(PowerMode::Balanced))
}

fn set_power_mode(m: PowerMode) {
    if let Some(f) = powrprof(windows::core::s!("PowerSetActiveOverlayScheme")) {
        let set: SetOverlay = unsafe { std::mem::transmute(f) };
        unsafe { set(m.guid()) };
    }
}

// ---------- Night light and Focus ----------
//
// Windows has no public API for either, so both use what Windows itself keeps:
// Night light's settings blob in the registry, and the shell's quiet-hours
// state (WNF). Either can stop working after a Windows update.

pub fn restore_on_exit() {
    night_light::restore();
}

mod night_light {
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_BINARY, RRF_RT_REG_BINARY, RegGetValueW, RegSetKeyValueW,
    };
    use windows::Win32::UI::ColorSystem::SetDeviceGammaRamp;
    use windows::core::{HSTRING, w};

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
    /// Each record in the blob starts with this.
    const RECORD: [u8; 4] = [0x43, 0x42, 0x01, 0x00];
    /// In the inner record, this right after the header means "on".
    const ON: [u8; 2] = [0x02, 0x01];

    /// The screen is warmed by Brim's own gamma ramp (when Night light was never set up).
    static WARM: AtomicBool = AtomicBool::new(false);

    fn read() -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 256];
        let mut len = buf.len() as u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(KEY),
                w!("Data"),
                RRF_RT_REG_BINARY,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
            .ok()
            .ok()?;
        }
        buf.truncate(len as usize);
        Some(buf)
    }

    /// Where the inner record's header starts: the second record in the blob.
    fn inner(blob: &[u8]) -> Option<usize> {
        let mut at = blob.windows(4).enumerate().filter(|(_, w)| *w == RECORD);
        at.next()?;
        at.next()
            .map(|(i, _)| i)
            .filter(|&i| i > 0 && i + 6 <= blob.len())
    }

    pub(super) fn is_on(blob: &[u8]) -> Option<bool> {
        let i = inner(blob)?;
        Some(blob[i + 4..i + 6] == ON)
    }

    /// The blob with Night light turned on or off, stamped with `now` (Unix seconds)
    /// so Windows notices. None when it already is, or the blob looks unfamiliar.
    pub(super) fn switched(blob: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
        if is_on(blob)? == on {
            return None;
        }
        let i = inner(blob)?;
        let mut out = blob.to_vec();
        // The byte before the inner record is its length.
        if on {
            out.splice(i + 4..i + 4, ON);
            out[i - 1] = out[i - 1].checked_add(2)?;
        } else {
            out.drain(i + 4..i + 6);
            out[i - 1] = out[i - 1].checked_sub(2)?;
        }
        // The last-changed time: 0x2A 0x06, then five bytes of base-128 seconds.
        let t = out.windows(2).position(|w| w == [0x2A, 0x06])? + 2;
        let stamp = out.get_mut(t..t + 5)?;
        for (k, b) in stamp.iter_mut().enumerate() {
            let bits = ((now >> (7 * k)) & 0x7F) as u8;
            *b = if k < 4 { bits | 0x80 } else { bits };
        }
        Some(out)
    }

    pub(super) fn get() -> Option<bool> {
        match read() {
            Some(blob) => is_on(&blob),
            None => Some(WARM.load(Ordering::Relaxed)),
        }
    }

    pub fn set(on: bool) {
        let Some(blob) = read() else {
            return gamma(on);
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Some(new) = switched(&blob, on, now) {
            unsafe {
                let _ = RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(KEY),
                    w!("Data"),
                    REG_BINARY.0,
                    Some(new.as_ptr().cast()),
                    new.len() as u32,
                );
            }
        }
    }

    /// Warm the screen (less blue, a little less green) or put it back.
    fn gamma(warm: bool) {
        let scale = if warm { [1.0, 0.86, 0.68] } else { [1.0; 3] };
        let mut ramp = [[0u16; 256]; 3];
        for (c, row) in ramp.iter_mut().enumerate() {
            for (i, v) in row.iter_mut().enumerate() {
                *v = ((i as f32 * 257.0) * scale[c]) as u16;
            }
        }
        unsafe {
            let dc = GetDC(None);
            if SetDeviceGammaRamp(dc, ramp.as_ptr().cast()).as_bool() {
                WARM.store(warm, Ordering::Relaxed);
            }
            ReleaseDC(None, dc);
        }
    }

    /// Undo Brim's own warming, so the screen isn't left orange after Brim quits.
    pub fn restore() {
        if WARM.load(Ordering::Relaxed) {
            gamma(false);
        }
    }
}

mod focus {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};

    /// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED: 0 off, 1 priority only, 2 alarms only.
    const QUIET_HOURS: u64 = 0x0D83_063E_A3BF_1C75;

    type Query = unsafe extern "system" fn(
        *const u64,
        *const core::ffi::c_void,
        *const core::ffi::c_void,
        *mut u32,
        *mut core::ffi::c_void,
        *mut u32,
    ) -> i32;
    type Update = unsafe extern "system" fn(
        *const u64,
        *const core::ffi::c_void,
        u32,
        *const core::ffi::c_void,
        *const core::ffi::c_void,
        u32,
        u32,
    ) -> i32;

    fn ntdll(name: windows::core::PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
        unsafe { GetProcAddress(GetModuleHandleW(w!("ntdll.dll")).ok()?, name) }
    }

    pub fn set(on: bool) {
        let Some(f) = ntdll(s!("NtUpdateWnfStateData")) else {
            return;
        };
        let update: Update = unsafe { std::mem::transmute(f) };
        // On is "priority only", what the Focus button in Windows turns on.
        let value: u32 = if on { 1 } else { 0 };
        let null = std::ptr::null();
        unsafe {
            update(
                &QUIET_HOURS,
                (&value as *const u32).cast(),
                4,
                null,
                null,
                0,
                0,
            )
        };
    }

    pub(super) fn get() -> Option<bool> {
        let query: Query = unsafe { std::mem::transmute(ntdll(s!("NtQueryWnfStateData"))?) };
        let (mut stamp, mut value, mut len) = (0u32, 0u32, 4u32);
        let null = std::ptr::null();
        let status = unsafe {
            query(
                &QUIET_HOURS,
                null,
                null,
                &mut stamp,
                (&mut value as *mut u32).cast(),
                &mut len,
            )
        };
        (status == 0).then_some(value != 0)
    }
}

#[cfg(test)]
mod night_light_tests {
    use super::night_light::{is_on, switched};

    #[test]
    fn switches_the_blob() {
        // Outer record, a stamp, then the inner record (length 0x13) with no "on" mark.
        let mut off = vec![0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06];
        off.extend([0x80, 0x80, 0x80, 0x80, 0x01, 0x2A, 0x2B, 0x0E, 0x13]);
        off.extend([0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0x00]);
        assert_eq!(is_on(&off), Some(false));
        let on = switched(&off, true, 1_765_000_000).unwrap();
        assert_eq!(is_on(&on), Some(true));
        assert_eq!(on.len(), off.len() + 2);
        assert_eq!(on[18], 0x15, "inner length grows by two");
        let stamp = &on[10..15];
        let back = stamp
            .iter()
            .enumerate()
            .fold(0u64, |t, (k, b)| t | ((*b as u64 & 0x7F) << (7 * k)));
        assert_eq!(back, 1_765_000_000);
        assert_eq!(switched(&on, true, 0), None, "already on");
        let again = switched(&on, false, 1_765_000_000).unwrap();
        assert_eq!(again, {
            let mut o = off.clone();
            o[10..15].copy_from_slice(stamp);
            o
        });
        assert_eq!(is_on(&[1, 2, 3]), None);
    }

    #[test]
    #[ignore = "live: reads this PC's Night light and Focus state"]
    fn reads_live_state() {
        let (n, f) = (super::night_light::get(), super::focus::get());
        println!("night light {n:?}, focus {f:?}");
        assert!(n.is_some() && f.is_some());
    }
}
