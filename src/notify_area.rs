//! The notification area's icons, for the tray on Brim's taskbar.
//!
//! Apps find Windows' taskbar by its window's class name and send it their tray
//! icons. Brim keeps a hidden window of that class in front of Windows' own,
//! notes each icon, and passes every message on to Windows' taskbar unchanged,
//! so Windows' own tray has every icon too and nothing is lost when Brim quits.

use eframe::egui::ColorImage;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[derive(Clone)]
pub struct TrayIcon {
    pub hwnd: isize,
    pub id: u32,
    guid: Option<[u8; 16]>,
    msg: u32,
    version: u32,
    pub tip: String,
    pub icon: Option<Arc<ColorImage>>,
    pub hidden: bool,
}

/// The icons, in the order they came.
pub static ICONS: Mutex<Vec<TrayIcon>> = Mutex::new(Vec::new());
/// Goes up whenever an icon changes.
pub static REV: AtomicU64 = AtomicU64::new(0);
static WND: AtomicIsize = AtomicIsize::new(0);

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 1;

/// One tray message: the command and the 32-bit NOTIFYICONDATA after it.
#[derive(Debug, PartialEq)]
struct Note {
    cmd: u32,
    hwnd: isize,
    id: u32,
    flags: u32,
    msg: u32,
    icon: u32,
    tip: String,
    state: u32,
    mask: u32,
    version: u32,
    guid: [u8; 16],
}

fn parse(b: &[u8]) -> Option<Note> {
    let u = |o: usize| {
        b.get(o..o + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let n = 8; // after the signature and the command
    let tip = b
        .get(n + 24..n + 280)
        .map(|s| {
            let w: Vec<u16> = s
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&c| c != 0)
                .collect();
            String::from_utf16_lossy(&w)
        })
        .unwrap_or_default();
    let mut guid = [0u8; 16];
    if let Some(g) = b.get(n + 936..n + 952) {
        guid.copy_from_slice(g);
    }
    Some(Note {
        cmd: u(4)?,
        hwnd: u(n + 4)? as i32 as isize, // handles are 32-bit values, sign-extended
        id: u(n + 8)?,
        flags: u(n + 12)?,
        msg: u(n + 16)?,
        icon: u(n + 20)?,
        tip,
        state: u(n + 280).unwrap_or(0),
        mask: u(n + 284).unwrap_or(0),
        version: u(n + 800).unwrap_or(0),
        guid,
    })
}

/// Note what a message says; false when it names an icon Brim doesn't have.
fn take(n: Note) -> bool {
    let mut icons = ICONS.lock().unwrap();
    let by_guid = n.flags & NIF_GUID != 0;
    let at = icons.iter().position(|i| {
        if by_guid {
            i.guid == Some(n.guid)
        } else {
            i.hwnd == n.hwnd && i.id == n.id
        }
    });
    match n.cmd {
        NIM_ADD | NIM_MODIFY => {
            let i = match at {
                Some(i) => i,
                None if n.cmd == NIM_MODIFY => return false,
                None => {
                    icons.push(TrayIcon {
                        hwnd: n.hwnd,
                        id: n.id,
                        guid: by_guid.then_some(n.guid),
                        msg: 0,
                        version: 0,
                        tip: String::new(),
                        icon: None,
                        hidden: false,
                    });
                    icons.len() - 1
                }
            };
            let t = &mut icons[i];
            if n.hwnd != 0 {
                (t.hwnd, t.id) = (n.hwnd, n.id);
            }
            if n.flags & NIF_MESSAGE != 0 {
                t.msg = n.msg;
            }
            if n.flags & NIF_ICON != 0 {
                t.icon = picture(n.icon).map(Arc::new);
            }
            if n.flags & NIF_TIP != 0 {
                t.tip = n.tip;
            }
            if n.flags & NIF_STATE != 0 && n.mask & NIS_HIDDEN != 0 {
                t.hidden = n.state & NIS_HIDDEN != 0;
            }
        }
        NIM_DELETE => match at {
            Some(i) => {
                icons.remove(i);
            }
            None => return false,
        },
        NIM_SETVERSION => {
            if let Some(i) = at {
                icons[i].version = n.version;
            }
        }
        _ => return true,
    }
    REV.fetch_add(1, Ordering::Relaxed);
    true
}

/// The icon's picture (an icon handle is good in every process).
fn picture(h: u32) -> Option<ColorImage> {
    let h = HICON(h as i32 as isize as *mut _);
    if h.is_invalid() {
        return None;
    }
    unsafe {
        let copy = CopyIcon(h).ok()?;
        let img = crate::sys::icon_to_image(copy);
        let _ = DestroyIcon(copy);
        img
    }
}

/// Pass a message on to Windows' taskbar and give back its answer.
fn forward(m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(to) = crate::taskbar::explorer_tray() else {
        return LRESULT(0);
    };
    let mut out = 0usize;
    unsafe { SendMessageTimeoutW(to, m, wp, lp, SMTO_ABORTIFHUNG, 3000, Some(&mut out)) };
    LRESULT(out as isize)
}

fn taskbar_created() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA => {
            let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
            // 1: a tray icon. Others (0: appbars, 3: icon places) only pass through.
            let note = (cds.dwData == 1 && !cds.lpData.is_null()).then(|| {
                let b = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
                parse(b)
            });
            let r = forward(m, wp, lp);
            if let Some(Some(n)) = note {
                let add = n.cmd == NIM_ADD;
                // Windows' tray already had it (it was there before Brim listened): fine.
                if take(n) && add {
                    return LRESULT(1);
                }
            }
            r
        }
        WM_TIMER => {
            keep_in_front(h);
            // Icons whose app went away without saying so.
            let mut icons = ICONS.lock().unwrap();
            let before = icons.len();
            icons.retain(|i| unsafe { IsWindow(Some(HWND(i.hwnd as *mut _))) }.as_bool());
            if icons.len() != before {
                REV.fetch_add(1, Ordering::Relaxed);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(h) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        m if m >= WM_USER && m != taskbar_created() => forward(m, wp, lp),
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

/// First in line for apps looking for the taskbar.
fn keep_in_front(h: HWND) {
    if unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok() != Some(h) {
        let _ = unsafe {
            SetWindowPos(
                h,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }
}

/// Start listening (once); apps are asked to send their icons again.
pub fn start() {
    if WND.load(Ordering::Relaxed) != 0 {
        return;
    }
    WND.store(-1, Ordering::Relaxed);
    std::thread::spawn(|| unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: w!("Shell_TrayWnd"),
            ..Default::default()
        };
        RegisterClassW(&class); // fails harmlessly the second time
        let Ok(h) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("Shell_TrayWnd"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        ) else {
            WND.store(0, Ordering::Relaxed);
            return;
        };
        WND.store(h.0 as isize, Ordering::Relaxed);
        keep_in_front(h);
        SetTimer(Some(h), 1, 2000, None);
        let _ = PostMessageW(Some(HWND_BROADCAST), taskbar_created(), WPARAM(0), LPARAM(0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        WND.store(0, Ordering::Relaxed);
        ICONS.lock().unwrap().clear();
        REV.fetch_add(1, Ordering::Relaxed);
    });
}

/// Stop listening (Windows' tray has every icon already).
pub fn stop() {
    let h = WND.load(Ordering::Relaxed);
    if h > 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// Put the hidden window where the bar is, for apps that place their tray
/// windows by the taskbar's.
pub fn follow(r: [i32; 4]) {
    let h = WND.load(Ordering::Relaxed);
    if h > 0 {
        let _ = unsafe {
            SetWindowPos(
                HWND(h as *mut _),
                None,
                r[0],
                r[1],
                r[2],
                r[3],
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }
}

/// Click an icon as Windows' tray does: the app hears a press and a release
/// (and, newer apps, a select or a context menu). `at` is the screen point.
pub fn click(t: &TrayIcon, right: bool, at: (i32, i32)) {
    if t.msg == 0 {
        return;
    }
    let hwnd = HWND(t.hwnd as *mut _);
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // Its menu or window may come to the front.
        let _ = AllowSetForegroundWindow(pid);
    }
    let (down, up, then) = if right {
        (WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU)
    } else {
        (WM_LBUTTONDOWN, WM_LBUTTONUP, WM_USER) // NIN_SELECT
    };
    let send = |ev: u32| {
        let (wp, lp) = if t.version >= 4 {
            let xy = (at.0 as u16 as usize) | ((at.1 as u16 as usize) << 16);
            (xy, ev as usize | ((t.id as usize & 0xFFFF) << 16))
        } else {
            (t.id as usize, ev as usize)
        };
        let _ = unsafe { PostMessageW(Some(hwnd), t.msg, WPARAM(wp), LPARAM(lp as isize)) };
    };
    send(down);
    send(up);
    if t.version >= 4 {
        send(then);
    }
}

/// The icons turned on under "Other system tray icons" in Windows' settings,
/// by their app's file name (lowercase).
pub fn promoted() -> Vec<String> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    let base = r"Control Panel\NotifyIconSettings";
    crate::sys::reg_subkeys(HKEY_CURRENT_USER, base)
        .into_iter()
        .filter_map(|k| {
            let key = format!(r"{base}\{k}");
            (crate::sys::reg_dword(HKEY_CURRENT_USER, &key, "IsPromoted")? == 1).then(|| {
                let path = crate::sys::reg_string(HKEY_CURRENT_USER, &key, "ExecutablePath")?;
                Some(file_name(&path))
            })?
        })
        .collect()
}

pub fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_tray_message() {
        let mut b = vec![0u8; 8 + 956];
        b[0..4].copy_from_slice(&0x3475_3423u32.to_le_bytes());
        b[4..8].copy_from_slice(&NIM_ADD.to_le_bytes());
        let n = 8;
        b[n + 4..n + 8].copy_from_slice(&0x0012_34u32.to_le_bytes());
        b[n + 8..n + 12].copy_from_slice(&7u32.to_le_bytes());
        b[n + 12..n + 16].copy_from_slice(&(NIF_MESSAGE | NIF_TIP).to_le_bytes());
        b[n + 16..n + 20].copy_from_slice(&0x8001u32.to_le_bytes());
        for (i, c) in "Hi".encode_utf16().enumerate() {
            b[n + 24 + i * 2..n + 26 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        b[n + 800..n + 804].copy_from_slice(&4u32.to_le_bytes());
        let note = parse(&b).unwrap();
        assert_eq!((note.cmd, note.hwnd, note.id, note.msg), (NIM_ADD, 0x1234, 7, 0x8001));
        assert_eq!((note.tip.as_str(), note.version), ("Hi", 4));
        // Old apps send a shorter structure: still read, without the newer parts.
        assert_eq!(parse(&b[..8 + 88]).unwrap().version, 0);
        assert!(parse(&b[..10]).is_none());
        assert_eq!(file_name(r"C:\Apps\Tool.EXE"), "tool.exe");
    }
}
