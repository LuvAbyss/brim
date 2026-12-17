//! Frames per second of the app in front, for the gamer overlay.
//!
//! Games tell Windows each frame they present: Direct3D 10/11/12 through the
//! DXGI provider (Present_Start, event 42), Direct3D 9 through its own
//! (Present_Start, event 1). A real-time event trace session counts those per
//! process. Starting a session needs admin rights or membership of Performance
//! Log Users; `ask_permission` adds the user to that group, which counts from
//! their next sign-in.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, w};

const NAME: PCWSTR = w!("Brim frame counter");
const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Starting,
    Counting,
    /// The user isn't allowed to start an event trace session (yet).
    NeedsPermission,
    Failed(String),
}

/// Present times (performance counter ticks) per process, newest last.
static PRESENTS: Mutex<Option<HashMap<u32, VecDeque<i64>>>> = Mutex::new(None);

/// The counting session, stopped when dropped.
pub struct Fps {
    pub state: Arc<Mutex<State>>,
}

impl Fps {
    pub fn start() -> Fps {
        let state = Arc::new(Mutex::new(State::Starting));
        let st = state.clone();
        std::thread::spawn(move || {
            let end = run(&st);
            let mut s = st.lock().unwrap();
            if *s == State::Starting || *s == State::Counting {
                *s = end;
            }
        });
        Fps { state }
    }
}

impl Drop for Fps {
    fn drop(&mut self) {
        stop_session();
        *PRESENTS.lock().unwrap() = None;
    }
}

/// The event trace settings block: the fixed part, then room for the name.
#[repr(C)]
struct Props {
    p: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

fn props() -> Box<Props> {
    let mut b = Box::new(Props {
        p: EVENT_TRACE_PROPERTIES::default(),
        name: [0; 64],
    });
    b.p.Wnode.BufferSize = size_of::<Props>() as u32;
    b.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    b.p.Wnode.ClientContext = 1; // timestamps in performance counter ticks
    b.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    b.p.FlushTimer = 1;
    b.p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    b
}

/// Stop our session, also one left over from a Brim that didn't exit cleanly.
fn stop_session() {
    let mut p = props();
    unsafe {
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            NAME,
            &mut p.p,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
}

/// Runs until the session is stopped; returns why it ended early, if it did.
fn run(state: &Mutex<State>) -> State {
    stop_session();
    let mut p = props();
    let mut handle = CONTROLTRACE_HANDLE::default();
    let e = unsafe { StartTraceW(&mut handle, NAME, &mut p.p) };
    if e == ERROR_ACCESS_DENIED {
        return State::NeedsPermission;
    }
    if e != ERROR_SUCCESS {
        return State::Failed(crate::i18n::trf(
            "Windows wouldn't start counting (error {}).",
            &[&(e.0)],
        ));
    }
    for provider in [DXGI, D3D9] {
        unsafe {
            let _ = EnableTraceEx2(
                handle,
                &provider,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                TRACE_LEVEL_INFORMATION as u8,
                0,
                0,
                0,
                None,
            );
        }
    }
    *PRESENTS.lock().unwrap() = Some(HashMap::new());
    let mut name: Vec<u16> = unsafe { NAME.as_wide() }.to_vec();
    name.push(0);
    let mut log = EVENT_TRACE_LOGFILEW {
        LoggerName: PWSTR(name.as_mut_ptr()),
        ..Default::default()
    };
    log.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(on_event);
    let trace = unsafe { OpenTraceW(&mut log) };
    if trace.Value == u64::MAX {
        stop_session();
        return State::Failed("Windows wouldn't open the frame events.".into());
    }
    *state.lock().unwrap() = State::Counting;
    unsafe {
        // Returns once the session is stopped.
        let _ = ProcessTrace(&[trace], None, None);
        let _ = CloseTrace(trace);
    }
    State::Failed("Counting stopped.".into())
}

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    let h = unsafe { &(*rec).EventHeader };
    let id = h.EventDescriptor.Id;
    if (h.ProviderId == DXGI && id == 42) || (h.ProviderId == D3D9 && id == 1) {
        if let Some(map) = PRESENTS.lock().unwrap().as_mut() {
            note(map, h.ProcessId, h.TimeStamp, ticks_per_second());
        }
    }
}

/// Keep two seconds of present times per process.
fn note(map: &mut HashMap<u32, VecDeque<i64>>, pid: u32, at: i64, second: i64) {
    let times = map.entry(pid).or_default();
    times.push_back(at);
    while times.front().is_some_and(|&t| t < at - 2 * second) {
        times.pop_front();
    }
}

/// Frames in the last full second that arrived, or None if the process hasn't
/// presented in the last three seconds (events arrive about a second late).
fn rate(times: &VecDeque<i64>, now: i64, second: i64) -> Option<u32> {
    let newest = *times.back()?;
    if newest < now - 3 * second {
        return None;
    }
    Some(times.iter().filter(|&&t| t > newest - second).count() as u32)
}

fn ticks_per_second() -> i64 {
    let mut f = 0;
    unsafe {
        let _ = QueryPerformanceFrequency(&mut f);
    }
    f.max(1)
}

/// Frames per second of the app with the foreground window, if it draws through Direct3D.
pub fn foreground() -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    let mut now = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        let _ = QueryPerformanceCounter(&mut now);
    }
    let map = PRESENTS.lock().unwrap();
    rate(map.as_ref()?.get(&pid)?, now, ticks_per_second())
}

/// Ask Windows (with its admin prompt) to add this user to Performance Log Users.
/// The group is named by its SID, the same in every language.
pub fn ask_permission() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let user = format!(
        "{}\\{}",
        std::env::var("USERDOMAIN").unwrap_or_default(),
        std::env::var("USERNAME").unwrap_or_default()
    )
    .replace('\'', "''");
    let args = format!(
        "-NoProfile -WindowStyle Hidden -Command \"Add-LocalGroupMember -SID S-1-5-32-559 -Member '{user}'\""
    );
    unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            w!("powershell.exe"),
            &HSTRING::from(args),
            None,
            SW_HIDE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_last_second() {
        let mut map = HashMap::new();
        let s = 1000;
        for i in 0..300 {
            note(&mut map, 7, i * 10, s); // 100 frames a second for 3 seconds
        }
        let t = &map[&7];
        assert_eq!(t.len(), 201); // two seconds kept, both ends included
        assert_eq!(rate(t, 3000, s), Some(100));
        assert_eq!(rate(t, 2990 + 3 * s + 1, s), None); // gone quiet
    }

    /// Needs admin or Performance Log Users: `cargo test fps_live -- --ignored`.
    #[test]
    #[ignore]
    fn fps_live() {
        let f = Fps::start();
        std::thread::sleep(std::time::Duration::from_secs(2));
        println!("{:?}", f.state.lock().unwrap());
    }
}
