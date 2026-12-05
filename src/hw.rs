//! The Controls tab's hardware: screen brightness, Wi-Fi and Bluetooth radios,
//! battery, the Windows power mode, and locking the PC. Slow calls run on a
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
    pub const ALL: [PowerMode; 3] = [PowerMode::Battery, PowerMode::Balanced, PowerMode::Performance];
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
}

#[derive(Clone, Copy, Default)]
pub struct Battery {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
}

pub enum HwCmd {
    Brightness(f32),
    Wifi(bool),
    Bluetooth(bool),
    PowerMode(PowerMode),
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
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() || s.BatteryFlag == 128 || s.BatteryLifePercent == 255 {
        return Battery::default();
    }
    Battery { present: true, percent: s.BatteryLifePercent.min(100), charging: s.ACLineStatus == 1 }
}

pub fn lock_pc() {
    let _ = unsafe { windows::Win32::System::Shutdown::LockWorkStation() };
}

fn worker(state: Arc<Mutex<HwState>>, rx: Receiver<HwCmd>, ctx: egui::Context) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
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
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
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
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
        PHYSICAL_MONITOR, SetMonitorBrightness,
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
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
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
    Radio::GetRadiosAsync().and_then(|op| op.join()).map(|list| list.into_iter().collect()).unwrap_or_default()
}

fn radio_on(list: &[Radio], kind: RadioKind) -> Option<bool> {
    let r = list.iter().find(|r| r.Kind().ok() == Some(kind))?;
    Some(r.State().ok()? == RadioState::On)
}

fn set_radio(kind: RadioKind, on: bool) {
    if let Some(r) = radios().into_iter().find(|r| r.Kind().ok() == Some(kind)) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|op| op.join());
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
    PowerMode::ALL.into_iter().find(|m| m.guid() == g).or(Some(PowerMode::Balanced))
}

fn set_power_mode(m: PowerMode) {
    if let Some(f) = powrprof(windows::core::s!("PowerSetActiveOverlayScheme")) {
        let set: SetOverlay = unsafe { std::mem::transmute(f) };
        unsafe { set(m.guid()) };
    }
}
