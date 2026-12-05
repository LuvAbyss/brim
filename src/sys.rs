//! Thin wrappers over the Windows calls Brim needs: registry, autostart,
//! cursor, clock, shell thumbnails, dragging files out, and opening things.

use std::ffi::c_void;

use eframe::egui::ColorImage;
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW,
    HBITMAP, ReleaseDC,
};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::DROPEFFECT_COPY;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, REG_SZ,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, IShellItemArray, IShellItemImageFactory, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Brim");

/// Read a string value from the registry.
pub fn reg_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let (subkey, value) = (HSTRING::from(subkey), HSTRING::from(value));
    unsafe {
        let mut len = 0u32;
        RegGetValueW(root, &subkey, &value, RRF_RT_REG_SZ, None, None, Some(&mut len)).ok().ok()?;
        let mut buf = vec![0u16; len as usize / 2 + 1];
        RegGetValueW(
            root,
            &subkey,
            &value,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

pub fn autostart_enabled() -> bool {
    reg_string(HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Run", "Brim").is_some()
}

/// Add or remove Brim from the per-user Run key, so it starts at sign-in.
pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let cmd: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ.0,
                Some(cmd.as_ptr() as *const c_void),
                (cmd.len() * 2) as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        }
    }
}

/// This process's top-level window titled "Brim" (the island).
pub fn own_window() -> Option<HWND> {
    own_window_titled("Brim")
}

/// Ask Windows 11 to round a window's corners.
pub fn round_corners(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    let pref = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const c_void, 4);
    }
}

/// This process's top-level window with this title.
pub fn own_window_titled(title: &str) -> Option<HWND> {
    let title = HSTRING::from(title);
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    let pid = std::process::id();
    let mut after: Option<HWND> = None;
    loop {
        let h = unsafe { FindWindowExW(None, after, PCWSTR::null(), &title) }.ok()?;
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut owner)) };
        if owner == pid {
            return Some(h);
        }
        after = Some(h);
    }
}

/// No Windows 11 rounded corners or border on the transparent window.
pub fn plain_window(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    unsafe {
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const c_void, 4);
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const _ as *const c_void, 4);
    }
}

/// Limit the window to a rounded rectangle `[left, top, right, bottom, corner diameter]`
/// (physical pixels, window-relative). All zeros hides it.
pub fn set_round_region(hwnd: HWND, r: [i32; 5]) {
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    unsafe {
        let rgn = CreateRoundRectRgn(r[0], r[1], r[2], r[3], r[4], r[4]);
        SetWindowRgn(hwnd, Some(rgn), true); // Windows owns the region from here on
    }
}

/// Keep the notch out of screen recordings and screenshots (Windows 10 2004+).
pub fn exclude_from_capture(hwnd: HWND, exclude: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
    let _ = unsafe { SetWindowDisplayAffinity(hwnd, if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
}

/// Cursor position in physical pixels.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

/// Changes every time anything is copied, so the clipboard is only read when needed.
pub fn clipboard_sequence() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// Open a file, folder or URL (including steam:// and other app links) with its default handler.
pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL);
    }
}

pub fn show_in_folder(path: &str) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn();
}

/// The thumbnail Explorer would show for `path` (a picture preview, or the file's icon).
/// Call from a thread with COM initialised.
pub fn shell_thumbnail(path: &str, size: i32) -> Option<ColorImage> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bmp = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK).ok()?;
        let img = bitmap_to_image(bmp);
        let _ = DeleteObject(bmp.into());
        img
    }
}

unsafe fn bitmap_to_image(bmp: HBITMAP) -> Option<ColorImage> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let rows = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if rows == 0 {
            return None;
        }
        let opaque = px.chunks_exact(4).all(|p| p[3] == 0); // 24-bit source: no alpha at all
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2); // BGRA -> RGBA
            if opaque {
                p[3] = 255;
            }
        }
        Some(ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px))
    }
}

/// Start a real Windows drag of these files, so they can be dropped into Explorer,
/// a chat app or an email. Blocks until the drop finishes. Copies; never moves.
pub fn drag_out(paths: &[String]) {
    unsafe {
        let mut pidls: Vec<*const ITEMIDLIST> = Vec::new();
        for p in paths {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(&HSTRING::from(p.as_str()), None, &mut pidl, 0, None).is_ok() {
                pidls.push(pidl);
            }
        }
        if !pidls.is_empty()
            && let Ok(items) = SHCreateShellItemArrayFromIDLists(&pidls) as windows::core::Result<IShellItemArray>
            && let Ok(data) = items.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)
        {
            let _ = SHDoDragDrop(None, &data, None, DROPEFFECT_COPY);
        }
        for p in pidls {
            CoTaskMemFree(Some(p as *const c_void));
        }
    }
}

/// Caps Lock and Num Lock (on/off).
pub fn lock_keys() -> (bool, bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL, VK_NUMLOCK};
    unsafe { (GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0, GetKeyState(VK_NUMLOCK.0 as i32) & 1 != 0) }
}

/// Is the main screen covered by a maximized or full-screen window (other than the desktop)?
pub fn main_screen_covered() -> bool {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed};
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        if own_window().is_some_and(|me| me == h) {
            return false;
        }
        let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if MonitorFromWindow(h, MONITOR_DEFAULTTONULL) != primary {
            return false;
        }
        if IsZoomed(h).as_bool() {
            return true;
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if !GetMonitorInfoW(primary, &mut info).as_bool() || GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let m = info.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// A user folder such as Pictures or Videos (follows OneDrive and other redirects).
pub fn known_folder(id: &windows::core::GUID, fallback: &str) -> std::path::PathBuf {
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            if !s.is_empty() {
                return s.into();
            }
        }
    }
    std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join(fallback)
}

pub fn pictures_dir() -> std::path::PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures, "Pictures")
}

pub fn videos_dir() -> std::path::PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Videos, "Videos")
}

/// Ask for files with the standard Open dialog, on its own thread. `done` gets the chosen paths.
pub fn pick_files(multi: bool, title: &'static str, done: impl FnOnce(Vec<String>) + Send + 'static) {
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
        use windows::Win32::UI::Shell::{FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
        let mut out = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if let Ok(d) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) {
                let mut opts = d.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM;
                if multi {
                    opts |= FOS_ALLOWMULTISELECT;
                }
                let _ = d.SetOptions(opts);
                let _ = d.SetTitle(&HSTRING::from(title));
                if d.Show(None).is_ok()
                    && let Ok(items) = d.GetResults()
                {
                    for i in 0..items.GetCount().unwrap_or(0) {
                        if let Ok(item) = items.GetItemAt(i)
                            && let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH)
                        {
                            out.push(p.to_string().unwrap_or_default());
                            CoTaskMemFree(Some(p.0 as *const c_void));
                        }
                    }
                }
            }
        }
        done(out);
    });
}

/// Save every screen as one PNG in Pictures\Screenshots. Returns its path.
pub fn screenshot() -> Result<std::path::PathBuf, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, SRCCOPY, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(mem, old);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok {
            let _ = DeleteObject(bmp.into());
            return Err("Windows didn't allow the screenshot".into());
        }
        let img = bitmap_to_image(bmp);
        let _ = DeleteObject(bmp.into());
        let img = img.ok_or("Couldn't read the screenshot")?;
        let dir = pictures_dir().join("Screenshots");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let t = windows::Win32::System::SystemInformation::GetLocalTime();
        let path = dir.join(format!(
            "Screenshot {}-{:02}-{:02} {:02}{:02}{:02}.png",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        ));
        let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
        image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

/// Windows' own icon for an installed app, by its app id.
pub fn app_icon_path(aumid: &str) -> String {
    format!("shell:AppsFolder\\{aumid}")
}

/// Local date and time.
pub fn local_time() -> windows::Win32::Foundation::SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}
