//! Thin wrappers over the Windows calls Brim needs: registry, autostart,
//! cursor, clock, shell thumbnails, dragging files out, and opening things.

use std::ffi::c_void;

use eframe::egui::ColorImage;
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, ReleaseDC,
};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::DROPEFFECT_COPY;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, IShellItemArray, IShellItemImageFactory, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName, SIIGBF_BIGGERSIZEOK,
    SIIGBF_RESIZETOFIT, ShellExecuteW,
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
        RegGetValueW(
            root,
            &subkey,
            &value,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut len),
        )
        .ok()
        .ok()?;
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
    reg_string(
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "Brim",
    )
    .is_some()
}

/// Add or remove Brim from the per-user Run key, so it starts at sign-in.
pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else {
                return;
            };
            let cmd: Vec<u16> = format!("\"{}\"", exe.display())
                .encode_utf16()
                .chain([0])
                .collect();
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
    use windows::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    let pref = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const c_void,
            4,
        );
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

/// Where the drawing area starts inside the window, in pixels. A borderless
/// window still keeps a 1 px resize frame on top, so this is usually (0, 1).
pub fn client_offset(hwnd: HWND) -> (i32, i32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let (mut r, mut o) = (RECT::default(), POINT::default());
    unsafe {
        if GetWindowRect(hwnd, &mut r).is_err() || !ClientToScreen(hwnd, &mut o).as_bool() {
            return (0, 0);
        }
    }
    (o.x - r.left, o.y - r.top)
}

/// No Windows 11 rounded corners or border on the transparent window.
pub fn plain_window(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    unsafe {
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const c_void,
            4,
        );
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &none as *const _ as *const c_void,
            4,
        );
    }
}

/// Windows' accent colour (Settings → Personalisation → Colours), read once.
pub fn windows_accent() -> Option<eframe::egui::Color32> {
    static ACCENT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    let v = *ACCENT.get_or_init(|| {
        use windows::Win32::System::Registry::RRF_RT_REG_DWORD;
        let mut v = 0u32;
        let mut len = 4u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(r"Software\Microsoft\Windows\DWM"),
                &HSTRING::from("AccentColor"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut c_void),
                Some(&mut len),
            )
        }
        .ok()
        .ok()
        .map(|_| v)
    });
    // Stored as 0xAABBGGRR.
    v.map(|v| eframe::egui::Color32::from_rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8))
}

/// The time now in a Windows time zone ("Tokyo Standard Time"), daylight
/// saving included, and its offset from this PC's time in minutes.
pub fn time_in_zone(key: &str) -> Option<(windows::Win32::Foundation::SYSTEMTIME, i64)> {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    use windows::Win32::System::Time::{
        DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation,
        SystemTimeToTzSpecificLocalTimeEx,
    };
    // Finding a zone walks Windows' whole list (about 30 ms), so each is found once.
    static ZONES: std::sync::Mutex<Vec<(String, Option<DYNAMIC_TIME_ZONE_INFORMATION>)>> =
        std::sync::Mutex::new(Vec::new());
    let mut zones = ZONES.lock().unwrap();
    let zone = match zones.iter().find(|z| z.0 == key) {
        Some(z) => z.1?,
        None => {
            let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
            let name = |z: &DYNAMIC_TIME_ZONE_INFORMATION| {
                let n = z
                    .TimeZoneKeyName
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(z.TimeZoneKeyName.len());
                String::from_utf16_lossy(&z.TimeZoneKeyName[..n])
            };
            let found = (0..)
                .map_while(|i| {
                    (unsafe { EnumDynamicTimeZoneInformation(i, &mut zone) } == 0)
                        .then(|| name(&zone))
                })
                .any(|k| k == key);
            zones.push((key.to_string(), found.then_some(zone)));
            if !found {
                return None;
            }
            zone
        }
    };
    drop(zones);
    let utc = unsafe { GetSystemTime() };
    let mut there = windows::Win32::Foundation::SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&zone), &utc, &mut there) }.ok()?;
    let mins = |t: &windows::Win32::Foundation::SYSTEMTIME| {
        crate::tabs::widgets::days_from_civil(t.wYear as i32, t.wMonth as u32, t.wDay as u32) * 1440
            + t.wHour as i64 * 60
            + t.wMinute as i64
    };
    Some((there, mins(&there) - mins(&local_time())))
}

/// Windows' reminder sound, without waiting for it.
pub fn chime() {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    unsafe {
        if !PlaySoundW(
            windows::core::w!("Notification.Reminder"),
            None,
            SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
        )
        .as_bool()
        {
            let _ = PlaySoundW(
                windows::core::w!("SystemNotification"),
                None,
                SND_ALIAS | SND_ASYNC,
            );
        }
    }
}

/// A Windows contrast theme is on.
pub fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Windows' Settings → Accessibility → Visual effects → Animation effects.
pub fn windows_animates() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut on = windows::core::BOOL(1);
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_err()
        || on.as_bool()
}

/// Make a see-through window a bare popup. Windows still gives a borderless
/// winit window title-bar styles, and with those it paints a dim frame behind
/// all of its transparent pixels.
pub fn bare_popup(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongW, SetWindowPos, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let strip = (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0;
        SetWindowLongW(hwnd, GWL_STYLE, ((style & !strip) | WS_POPUP.0) as i32);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    plain_window(hwnd);
}

/// Limit the window to a rounded rectangle `[left, top, right, bottom, corner
/// diameter, shoulder]` (physical pixels, window-relative). A shoulder above 0
/// makes it a notch: square on top, with concave shoulders that size wide. All zeros hides it.
pub fn set_round_region(hwnd: HWND, r: [i32; 6]) {
    use windows::Win32::Graphics::Gdi::{
        ALTERNATE, CombineRgn, CreatePolygonRgn, CreateRoundRectRgn, DeleteObject, RGN_OR,
        SetWindowRgn,
    };
    unsafe {
        // A notch's rounded rectangle reaches above the window, so its top corners are cut square.
        let top = if r[5] > 0 { r[1] - r[4] } else { r[1] };
        let rgn = CreateRoundRectRgn(r[0], top, r[2], r[3], r[4], r[4]);
        if r[5] > 0 {
            for (x, dir) in [(r[0], -1.0), (r[2] - 1, 1.0)] {
                let mut pts: Vec<POINT> = vec![POINT { x, y: r[1] }];
                let arc = crate::ui::shoulder_arc(
                    eframe::egui::Pos2::new(x as f32, r[1] as f32),
                    r[5] as f32,
                    dir,
                );
                pts.extend(arc.iter().map(|p| POINT {
                    x: p.x.round() as i32,
                    y: p.y.round() as i32,
                }));
                let s = CreatePolygonRgn(&pts, ALTERNATE);
                CombineRgn(Some(rgn), Some(rgn), Some(s), RGN_OR);
                let _ = DeleteObject(s.into());
            }
        }
        // No redraw: Windows would paint the newly uncovered edge white with GDI
        // before the next GPU frame lands (the flick while the island grows).
        // Brim redraws every frame while the island moves.
        SetWindowRgn(hwnd, Some(rgn), false); // Windows owns the region from here on
    }
}

/// Keep the notch out of screen recordings and screenshots (Windows 10 2004+).
pub fn exclude_from_capture(hwnd: HWND, exclude: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    let _ = unsafe {
        SetWindowDisplayAffinity(
            hwnd,
            if exclude {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            },
        )
    };
}

/// The left or right mouse button is held down (anywhere on screen).
pub fn mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    [VK_LBUTTON, VK_RBUTTON]
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0)
}

/// Cursor position in physical pixels.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

/// The screen under a point as Windows' handle value (0: off every screen).
pub fn monitor_at(x: i32, y: i32) -> isize {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.0 as isize
}

/// Changes every time anything is copied, so the clipboard is only read when needed.
pub fn clipboard_sequence() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// Open a file, folder or URL (including steam:// and other app links) with its default handler.
pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn show_in_folder(path: &str) {
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{path}"))
        .spawn();
}

/// The thumbnail Explorer would show for `path` (a picture preview, or the file's icon).
/// Call from a thread with COM initialised.
pub fn shell_thumbnail(path: &str, size: i32) -> Option<ColorImage> {
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bmp = factory
            .GetImage(
                SIZE { cx: size, cy: size },
                SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let img = bitmap_to_image(bmp);
        let _ = DeleteObject(bmp.into());
        img
    }
}

/// An icon's picture, with its own transparency.
pub fn icon_to_image(h: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<ColorImage> {
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(h, &mut info).ok()?;
        let img = if info.hbmColor.is_invalid() {
            None // a two-colour icon: rare in the tray
        } else {
            bitmap_to_image(info.hbmColor)
        };
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        img
    }
}

unsafe fn bitmap_to_image(bmp: HBITMAP) -> Option<ColorImage> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            bmp.into(),
            size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut c_void),
        ) == 0
        {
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
        let rows = GetDIBits(
            dc,
            bmp,
            0,
            h as u32,
            Some(px.as_mut_ptr() as *mut c_void),
            &mut info,
            DIB_RGB_COLORS,
        );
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
        Some(ColorImage::from_rgba_premultiplied(
            [w as usize, h as usize],
            &px,
        ))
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
            && let Ok(items) =
                SHCreateShellItemArrayFromIDLists(&pidls) as windows::core::Result<IShellItemArray>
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
pub fn lock_keys() -> (bool, bool, bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CAPITAL, VK_NUMLOCK, VK_SCROLL,
    };
    let on = |k: u16| unsafe { GetKeyState(k as i32) } & 1 != 0;
    (on(VK_CAPITAL.0), on(VK_NUMLOCK.0), on(VK_SCROLL.0))
}

/// Is a full-screen app (a game, a video, a slideshow) in front? Windows tracks
/// this for its own notifications.
pub fn fullscreen_app() -> bool {
    use windows::Win32::UI::Shell::{
        QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        SHQueryUserNotificationState,
    };
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| {
        s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE
    })
}

/// The screen the front window is on, as [left, top, right, bottom] in pixels.
pub fn foreground_screen() -> Option<[i32; 4]> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
        if m.is_invalid() || !GetMonitorInfoW(m, &mut info).as_bool() {
            return None;
        }
        let r = info.rcMonitor;
        Some([r.left, r.top, r.right, r.bottom])
    }
}

/// Is the main screen covered by a maximized or full-screen window (other than the desktop)?
pub fn main_screen_covered() -> bool {
    main_screen_covered_inner()
}

/// Bluetooth headphones, mice, keyboards and pads that report their charge to
/// Windows, as (name, percent), each name once.
pub fn device_batteries() -> Vec<(String, u8)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_FriendlyName, DEVPKEY_NAME, DEVPROPTYPE,
    };
    use windows::Win32::Foundation::DEVPROPKEY;
    // Windows' Bluetooth battery level, a byte from 0 to 100.
    const BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: windows::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    let mut out: Vec<(String, u8)> = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(
            None,
            windows::core::PCWSTR::null(),
            None,
            DIGCF_ALLCLASSES | DIGCF_PRESENT,
        ) else {
            return out;
        };
        let mut i = 0;
        loop {
            let mut dev = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(set, i, &mut dev).is_err() {
                break;
            }
            i += 1;
            let mut kind = DEVPROPTYPE::default();
            let mut level = [0u8; 1];
            if SetupDiGetDevicePropertyW(set, &dev, &BATTERY, &mut kind, Some(&mut level), None, 0)
                .is_err()
                || level[0] > 100
            {
                continue;
            }
            let mut buf = [0u8; 512];
            let name = [DEVPKEY_Device_FriendlyName, DEVPKEY_NAME]
                .iter()
                .find_map(|key| {
                    let mut size = 0u32;
                    SetupDiGetDevicePropertyW(
                        set,
                        &dev,
                        key,
                        &mut kind,
                        Some(&mut buf),
                        Some(&mut size),
                        0,
                    )
                    .ok()?;
                    let wide: Vec<u16> = buf[..size as usize]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|c| *c != 0)
                        .collect();
                    Some(String::from_utf16_lossy(&wide)).filter(|n| !n.trim().is_empty())
                });
            // One device shows up as several nodes (hands-free, stereo…): keep the first, by its plain name.
            let name = name.map(|n| {
                let mut n = n.trim().to_string();
                for tail in [
                    " Hands-Free AG",
                    " Hands-Free",
                    " Stereo",
                    " Avrcp Transport",
                ] {
                    if let Some(s) = n.strip_suffix(tail) {
                        n = s.to_string();
                    }
                }
                n
            });
            if let Some(name) = name
                && !out.iter().any(|d| d.0 == name)
            {
                out.push((name, level[0]));
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// A photo's or video's size, length and file size, as Windows' file properties
/// know them: "1920 × 1080 · 2:31 · 48 MB". None for other files.
pub fn media_info(path: &str) -> Option<String> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::{
        PropVariantToUInt32, PropVariantToUInt64,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::PropertiesSystem::{
        GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName,
    };
    let key = |fmtid: u128, pid: u32| PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(fmtid),
        pid,
    };
    let (video_w, video_h) = (
        key(0x64440491_4c8b_11d1_8b70_080036b11a03, 3),
        key(0x64440491_4c8b_11d1_8b70_080036b11a03, 4),
    );
    let (image_w, image_h) = (
        key(0x6444048f_4c8b_11d1_8b70_080036b11a03, 3),
        key(0x6444048f_4c8b_11d1_8b70_080036b11a03, 4),
    );
    let duration = key(0x64440490_4c8b_11d1_8b70_080036b11a03, 3); // in 100 ns units
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let store: IPropertyStore =
            SHGetPropertyStoreFromParsingName(&HSTRING::from(path), None, GPS_DEFAULT).ok()?;
        let u32_of = |k: &PROPERTYKEY| {
            store
                .GetValue(k)
                .ok()
                .and_then(|v| PropVariantToUInt32(&v).ok())
                .filter(|n| *n > 0)
        };
        let size = u32_of(&video_w)
            .zip(u32_of(&video_h))
            .or_else(|| u32_of(&image_w).zip(u32_of(&image_h)));
        let secs = store
            .GetValue(&duration)
            .ok()
            .and_then(|v| PropVariantToUInt64(&v).ok())
            .map(|d| d / 10_000_000)
            .filter(|s| *s > 0);
        if size.is_none() && secs.is_none() {
            return None;
        }
        let mut parts = Vec::new();
        if let Some((w, h)) = size {
            parts.push(format!("{w} × {h}"));
        }
        if let Some(s) = secs {
            parts.push(if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            } else {
                format!("{}:{:02}", s / 60, s % 60)
            });
        }
        if let Ok(m) = std::fs::metadata(path) {
            let b = m.len() as f64;
            parts.push(if b >= 1e9 {
                format!("{:.1} GB", b / 1e9)
            } else if b >= 1e6 {
                format!("{:.0} MB", b / 1e6)
            } else {
                format!("{:.0} KB", b / 1e3)
            });
        }
        Some(parts.join(" · "))
    }
}

/// A full-screen Direct3D app (a game) is in front, by Windows' own reckoning.
pub fn game_running() -> bool {
    use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// Seconds since the last mouse or keyboard input.
pub fn idle_secs() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return 0;
    }
    (unsafe { GetTickCount() }.wrapping_sub(info.dwTime) / 1000) as u64
}

/// The program file behind a window, such as C:\...\chrome.exe.
pub fn window_exe(h: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    unsafe {
        if h.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(proc);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// The app in front, by its program's name ("Code", "Chrome"), or None for the desktop.
pub fn foreground_app() -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let path = window_exe(unsafe { GetForegroundWindow() })?;
    let name = path
        .rsplit(['\\', '/'])
        .next()?
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE");
    if name.eq_ignore_ascii_case("explorer") {
        return None;
    }
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect())
}

fn main_screen_covered_inner() -> bool {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed,
    };
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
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
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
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
    std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join(fallback)
}

pub fn pictures_dir() -> std::path::PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures, "Pictures")
}

pub fn videos_dir() -> std::path::PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Videos, "Videos")
}

/// Ask for files with the standard Open dialog, on its own thread. `done` gets the chosen paths.
pub fn pick_files(
    multi: bool,
    title: &'static str,
    done: impl FnOnce(Vec<String>) + Send + 'static,
) {
    pick(multi, false, title, done);
}

/// Ask for one folder, the same way.
pub fn pick_folder(title: &'static str, done: impl FnOnce(Vec<String>) + Send + 'static) {
    pick(false, true, title, done);
}

fn pick(
    multi: bool,
    folders: bool,
    title: &'static str,
    done: impl FnOnce(Vec<String>) + Send + 'static,
) {
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        };
        use windows::Win32::UI::Shell::{
            FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog,
            IFileOpenDialog, SIGDN_FILESYSPATH,
        };
        let mut out = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if let Ok(d) =
                CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            {
                let mut opts = d.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM;
                if multi {
                    opts |= FOS_ALLOWMULTISELECT;
                }
                if folders {
                    opts |= FOS_PICKFOLDERS;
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

/// The main screen's refresh rate in hertz (60 if Windows won't say).
pub fn refresh_hz() -> u32 {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    static HZ: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *HZ.get_or_init(|| {
        let mut dm = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool();
        if ok && dm.dmDisplayFrequency > 1 { dm.dmDisplayFrequency } else { 60 }
    })
}

/// Every app in Windows' app list as (name, id), sorted by name.
/// Open one with `shell:AppsFolder\<id>`. Slow: call it off the UI thread.
pub fn all_apps() -> Vec<(String, String)> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, IEnumShellItems, IShellItem, SIGDN, SIGDN_NORMALDISPLAY,
        SIGDN_PARENTRELATIVEPARSING,
    };
    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None)
        else {
            return out;
        };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else {
            return out;
        };
        let text = |item: &IShellItem, how: SIGDN| {
            let p = item.GetDisplayName(how).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        };
        loop {
            let mut got = [None];
            let mut n = 0u32;
            if items.Next(&mut got, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            if let Some(item) = &got[0]
                && let (Some(name), Some(id)) =
                    (text(item, SIGDN_NORMALDISPLAY), text(item, SIGDN_PARENTRELATIVEPARSING))
            {
                out.push((name, id));
            }
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// Save every screen as one PNG in Pictures\Screenshots. Returns its path.
pub fn screenshot() -> Result<std::path::PathBuf, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, SRCCOPY,
        SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (w, h) = (
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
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
        let bytes: Vec<u8> = img
            .pixels()
            .iter()
            .flat_map(|c| [c.r(), c.g(), c.b(), 255])
            .collect();
        image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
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

/// Settings → Widgets → Time format: 0 follows Windows, 1 is 12-hour, 2 is 24-hour.
pub static TIME_FORMAT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// "14:05" or "2:05 PM", as Settings (or else Windows) says to show the time.
pub fn clock_text(hour: u16, minute: u16) -> String {
    static H24: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let h24 = match TIME_FORMAT.load(std::sync::atomic::Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => *H24.get_or_init(|| {
            use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_STIMEFORMAT};
            let mut buf = [0u16; 80];
            let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_STIMEFORMAT, Some(&mut buf)) };
            // A format with "H" counts hours 0..23.
            n <= 0 || String::from_utf16_lossy(&buf[..n as usize]).contains('H')
        }),
    };
    if h24 {
        format!("{hour:02}:{minute:02}")
    } else {
        let h = if hour % 12 == 0 { 12 } else { hour % 12 };
        format!("{h}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" })
    }
}

/// The screen colour under the pointer.
pub fn pixel_under_cursor() -> Option<[u8; 3]> {
    use windows::Win32::Graphics::Gdi::{CLR_INVALID, GetDC, GetPixel, ReleaseDC};
    let (x, y) = cursor_pos()?;
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y);
        ReleaseDC(None, dc);
        (c.0 != CLR_INVALID).then(|| [c.0 as u8, (c.0 >> 8) as u8, (c.0 >> 16) as u8])
    }
}

/// Every screen as [left, top, right, bottom] in physical pixels, the main one first.
pub fn monitors() -> Vec<[i32; 4]> {
    let mut found = screens();
    found.sort_by_key(|m| !m.0); // stable: main first, the rest in Windows' order
    found.into_iter().map(|m| m.1).collect()
}

/// Every screen in Windows' order: (is the main one, [left, top, right, bottom]).
pub fn screens() -> Vec<(bool, [i32; 4])> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    };
    use windows::core::BOOL;
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<(bool, [i32; 4])>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
            let r = info.rcMonitor;
            out.push((info.dwFlags & 1 != 0, [r.left, r.top, r.right, r.bottom])); // 1 = MONITORINFOF_PRIMARY
        }
        true.into()
    }
    let mut found: Vec<(bool, [i32; 4])> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(&mut found as *mut _ as isize),
        );
    }
    found
}

/// Screen brightness (0..100) as the power plan holds it. It follows the
/// brightness keys and slider at once and costs no WMI round trip, so it can be
/// polled for the brightness pop-up.
pub fn plan_brightness() -> Option<u32> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::System::Power::{
        GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex,
        SYSTEM_POWER_STATUS,
    };
    use windows::Win32::System::SystemServices::GUID_VIDEO_SUBGROUP;
    const BRIGHTNESS: windows::core::GUID =
        windows::core::GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);
    unsafe {
        let mut scheme = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut scheme).is_err() {
            return None;
        }
        let mut power = SYSTEM_POWER_STATUS::default();
        let on_battery = GetSystemPowerStatus(&mut power).is_ok() && power.ACLineStatus == 0;
        let mut v = 0u32;
        let err = if on_battery {
            PowerReadDCValueIndex(
                None,
                Some(scheme),
                Some(&GUID_VIDEO_SUBGROUP),
                Some(&BRIGHTNESS),
                &mut v,
            )
        } else {
            PowerReadACValueIndex(
                None,
                Some(scheme),
                Some(&GUID_VIDEO_SUBGROUP),
                Some(&BRIGHTNESS),
                &mut v,
            )
            .0
        };
        let _ = LocalFree(Some(HLOCAL(scheme as _)));
        (err == 0).then_some(v.min(100))
    }
}

pub(crate) fn reg_subkeys(root: HKEY, path: &str) -> Vec<String> {
    use windows::Win32::System::Registry::{KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW};
    let mut out = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key).is_err() {
            return out;
        }
        let mut buf = [0u16; 512];
        for i in 0.. {
            let mut len = buf.len() as u32;
            if RegEnumKeyExW(
                key,
                i,
                Some(windows::core::PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    out
}

pub(crate) fn reg_dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    use windows::Win32::System::Registry::RRF_RT_REG_DWORD;
    let mut v = 0u32;
    let mut len = 4u32;
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut c_void),
            Some(&mut len),
        )
    }
    .ok()
    .ok()?;
    Some(v)
}

fn reg_qword(root: HKEY, subkey: &str, value: &str) -> Option<u64> {
    use windows::Win32::System::Registry::RRF_RT_REG_QWORD;
    let mut v = 0u64;
    let mut len = 8u32;
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_QWORD,
            None,
            Some(&mut v as *mut u64 as *mut c_void),
            Some(&mut len),
        )
    }
    .ok()
    .ok()?;
    Some(v)
}

/// Apps that never light the sensor dot, comma separated ("Discord, obs64").
pub static SENSOR_IGNORE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Is another app using the microphone, and the camera, right now? Windows'
/// privacy records keep a start/stop time per app; a stop time of 0 means "still on".
pub fn sensors_in_use() -> (bool, bool) {
    let ignore: Vec<String> = SENSOR_IGNORE
        .lock()
        .unwrap()
        .split(',')
        .map(|n| n.trim().to_ascii_lowercase())
        .filter(|n| !n.is_empty())
        .collect();
    let busy = |cap: &str| {
        let base = format!(
            r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{cap}"
        );
        [base.clone(), format!(r"{base}\NonPackaged")]
            .iter()
            .any(|key| {
                reg_subkeys(HKEY_CURRENT_USER, key).iter().any(|app| {
                    let at = format!(r"{key}\{app}");
                    app != "NonPackaged"
                        && !app.to_ascii_lowercase().ends_with("brim.exe")
                        && !ignore
                            .iter()
                            .any(|n| app.to_ascii_lowercase().contains(n.as_str()))
                        && reg_qword(HKEY_CURRENT_USER, &at, "LastUsedTimeStart")
                            .is_some_and(|t| t > 0)
                        && reg_qword(HKEY_CURRENT_USER, &at, "LastUsedTimeStop") == Some(0)
                })
            })
    };
    (busy("microphone"), busy("webcam"))
}

pub fn downloads_dir() -> std::path::PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads, "Downloads")
}

/// The newest unfinished browser download: its final name and bytes so far.
/// Settings → Panels → Export folders: where an editor writes its renders,
/// separated by semicolons.
pub static EXPORT_DIRS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn export_dirs() -> Vec<std::path::PathBuf> {
    EXPORT_DIRS
        .lock()
        .unwrap()
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .collect()
}

/// A render being written in an export folder: the newest file that grew in the
/// last few seconds, as (name, bytes so far).
pub fn active_export() -> Option<(String, u64)> {
    let fresh = std::time::Duration::from_secs(4);
    export_dirs()
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|r| r.flatten())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let at = meta.modified().ok()?;
            (meta.is_file() && meta.len() > 0 && at.elapsed().is_ok_and(|a| a < fresh))
                .then(|| (at, e.file_name().to_string_lossy().into_owned(), meta.len()))
        })
        .max_by_key(|d| d.0)
        .map(|d| (d.1, d.2))
}

pub fn active_download() -> Option<(String, u64)> {
    const PARTIAL: [&str; 4] = ["crdownload", "part", "partial", "download"];
    std::fs::read_dir(downloads_dir())
        .ok()?
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension()?.to_str()?.to_ascii_lowercase();
            if !PARTIAL.contains(&ext.as_str()) {
                return None;
            }
            let meta = e.metadata().ok()?;
            Some((
                meta.modified().ok()?,
                path.file_stem()?.to_string_lossy().into_owned(),
                meta.len(),
            ))
        })
        .max_by_key(|d| d.0)
        .map(|d| (d.1, d.2))
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "reads this PC"]
    fn device_batteries() {
        eprintln!("{:?}", super::device_batteries());
    }

    #[test]
    #[ignore = "reads this PC"]
    fn media_info() {
        let video = std::fs::read_dir(super::videos_dir().join("Brim"))
            .ok()
            .and_then(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .find(|p| p.extension().is_some_and(|x| x == "mp4"))
            });
        eprintln!(
            "video {:?}",
            video.and_then(|p| super::media_info(&p.display().to_string()))
        );
        eprintln!(
            "png {:?}",
            super::media_info(r"C:\Windows\Web\Screen\img100.jpg")
        );
    }

    #[test]
    #[ignore = "reads this PC"]
    fn zone_lookup_is_quick() {
        let t = std::time::Instant::now();
        let r = super::time_in_zone("Tokyo Standard Time");
        eprintln!(
            "tokyo {:?} in {:?}",
            r.map(|x| (x.0.wHour, x.1)),
            t.elapsed()
        );
        let t = std::time::Instant::now();
        let _ = super::time_in_zone("Tokyo Standard Time");
        assert!(
            t.elapsed() < std::time::Duration::from_millis(5),
            "cached: {:?}",
            t.elapsed()
        );
    }

    #[test]
    #[ignore]
    fn reads_live_signals() {
        println!(
            "brightness {:?}, sensors {:?}, download {:?}",
            super::plan_brightness(),
            super::sensors_in_use(),
            super::active_download()
        );
        assert!(super::plan_brightness().is_some());
    }
}

/// Where a wallpaper window goes, made to exist if needed: Explorer splits a
/// WorkerW off when Progman gets message 0x052C. Newer Windows 11 keeps it as a
/// child of Progman, under the icons (SHELLDLL_DefView); there our window joins
/// Progman's children right under the icons. Older Windows has it as a top-level
/// window after the one holding the icons, and our window goes inside it.
/// Returns (parent, the window to sit under, if any).
fn wallpaper_host() -> Option<(HWND, Option<HWND>)> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, SMTO_NORMAL, SendMessageTimeoutW,
    };
    use windows::core::{BOOL, w};
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        for (wp, lp) in [(0xD, 1), (0, 0)] {
            let _ = SendMessageTimeoutW(
                progman,
                0x052C,
                WPARAM(wp),
                LPARAM(lp),
                SMTO_NORMAL,
                1000,
                None,
            );
        }
        if FindWindowExW(Some(progman), None, w!("WorkerW"), None).is_ok() {
            let icons = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).ok();
            return Some((progman, icons));
        }
        unsafe extern "system" fn each(top: HWND, out: LPARAM) -> BOOL {
            let icons = unsafe { FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None) };
            if icons.is_ok() {
                if let Ok(h) = unsafe { FindWindowExW(None, Some(top), w!("WorkerW"), None) } {
                    unsafe { *(out.0 as *mut Option<HWND>) = Some(h) };
                }
                return false.into();
            }
            true.into()
        }
        let mut found: Option<HWND> = None;
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
        found.map(|h| (h, None))
    }
}

/// Make one of our windows part of the wallpaper, covering `rect` (screen
/// pixels) under the desktop icons. False if the desktop has no place for it.
pub fn put_behind_icons(h: HWND, rect: [i32; 4]) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongW, SWP_NOACTIVATE, SWP_NOZORDER, SetParent, SetWindowLongW,
        SetWindowPos, WS_CHILD, WS_POPUP,
    };
    let Some((host, under)) = wallpaper_host() else {
        return false;
    };
    unsafe {
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, ((style & !WS_POPUP.0) | WS_CHILD.0) as i32);
        if SetParent(h, Some(host)).is_err() {
            return false;
        }
        let mut at = POINT {
            x: rect[0],
            y: rect[1],
        };
        let _ = ScreenToClient(host, &mut at);
        let (after, flags) = match under {
            Some(icons) => {
                // Progman draws without a redirection surface; a layered child
                // gets one of its own, so what we draw reaches the screen.
                use windows::Win32::Foundation::COLORREF;
                use windows::Win32::UI::WindowsAndMessaging::{
                    GWL_EXSTYLE, LWA_ALPHA, SetLayeredWindowAttributes, WS_EX_LAYERED,
                };
                // Already layered means the caller paints with UpdateLayeredWindow,
                // which stops working once SetLayeredWindowAttributes is called.
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                if ex & WS_EX_LAYERED.0 == 0 {
                    SetWindowLongW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as i32);
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                }
                (Some(icons), SWP_NOACTIVATE)
            }
            None => (None, SWP_NOZORDER | SWP_NOACTIVATE),
        };
        SetWindowPos(
            h,
            after,
            at.x,
            at.y,
            rect[2] - rect[0],
            rect[3] - rect[1],
            flags,
        )
        .is_ok()
    }
}

/// Have the desktop paint its own wallpaper again, after a live one goes away.
pub fn redraw_wallpaper() {
    use windows::Win32::Graphics::Gdi::{
        RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
    };
    if let Some((host, _)) = wallpaper_host() {
        unsafe {
            let _ = RedrawWindow(
                Some(host),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
    }
}
