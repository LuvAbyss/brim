//! Windows' own taskbar: hide it or let it auto-hide, and put it back as it was.

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, SW_HIDE, SW_SHOWNA, ShowWindow,
};
use windows::core::w;

/// Windows' main taskbar window: not Brim's own of the same name (see `tray`).
pub fn explorer_tray() -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let me = std::process::id();
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, w!("Shell_TrayWnd"), None) } {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid != me {
            return Some(h);
        }
        after = Some(h);
    }
    None
}

/// The main taskbar and the one on each other screen.
fn bars() -> Vec<HWND> {
    let mut out: Vec<HWND> = explorer_tray().into_iter().collect();
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) } {
        out.push(h);
        after = Some(h);
    }
    out
}

fn data() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: bars().first().copied().unwrap_or_default(),
        ..Default::default()
    }
}

fn autohide() -> bool {
    let mut d = data();
    (unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) }) as u32 & ABS_AUTOHIDE != 0
}

fn set_autohide(on: bool) {
    let mut d = data();
    d.lParam = LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 });
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}

/// Hide (or show) the taskbars, auto-hiding them so windows get the room.
/// `was` keeps the user's own auto-hide from before Brim changed it, saved so a
/// crash can still put it back on the next start.
pub fn apply(hidden: bool, auto: bool, was: &mut Option<bool>) {
    if hidden || auto {
        if was.is_none() {
            *was = Some(autohide());
        }
        if !autohide() {
            set_autohide(true);
        }
    } else if let Some(w) = was.take()
        && autohide() != w
    {
        set_autohide(w);
    }
    for h in bars() {
        let _ = unsafe { ShowWindow(h, if hidden { SW_HIDE } else { SW_SHOWNA }) };
    }
}

/// Windows shows its taskbar again now and then (after auto-hide changes, or
/// Explorer restarting): hide it again.
pub fn keep_hidden() {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    for h in bars() {
        if unsafe { IsWindowVisible(h) }.as_bool() {
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
        }
    }
}

/// Keep a strip along the bottom of the screen for Brim's bar, so maximized
/// windows stop above it. Calling it again moves the strip.
/// `edge`: 0 left, 2 right, 3 bottom (Windows' ABE_ numbers).
pub fn appbar_set(h: HWND, rect: [i32; 4], edge: u32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::Shell::{ABM_NEW, ABM_QUERYPOS, ABM_SETPOS};
    use windows::Win32::UI::WindowsAndMessaging::WM_APP;
    let mut d = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: WM_APP + 0x42,
        uEdge: edge,
        rc: RECT {
            left: rect[0],
            top: rect[1],
            right: rect[2],
            bottom: rect[3],
        },
        ..Default::default()
    };
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut d); // fails harmlessly once registered
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        // Windows moves the strip above its own taskbar's while that still keeps
        // its room; the bar sits on the bottom edge, so the strip goes there too.
        d.rc = RECT {
            left: rect[0],
            top: rect[1],
            right: rect[2],
            bottom: rect[3],
        };
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

/// Give the strip back.
pub fn appbar_remove(h: isize) {
    use windows::Win32::UI::Shell::ABM_REMOVE;
    let mut d = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: HWND(h as *mut _),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut d) };
}

/// Open Windows' Start, as its own Start button does.
pub fn open_start() {
    use windows::Win32::Foundation::WPARAM;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SC_TASKLIST, WM_SYSCOMMAND};
    if let Some(h) = explorer_tray() {
        let _ = unsafe {
            PostMessageW(
                Some(h),
                WM_SYSCOMMAND,
                WPARAM(SC_TASKLIST as usize),
                LPARAM(0),
            )
        };
    }
}
