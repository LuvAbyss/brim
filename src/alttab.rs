//! Brim's Alt+Tab: while it's on, Alt+Tab shows the open windows as a ring, a
//! fan of cards or a tilted stack instead of Windows' own switcher. Tab (and
//! Shift+Tab, the arrow keys) moves on, letting go of Alt switches, Esc stays,
//! and a click on a window picks it.
//!
//! A low-level keyboard hook on its own thread takes the keys, so a busy frame
//! never holds the keyboard up. Window pictures come from PrintWindow on a
//! worker thread and fill in as they arrive.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, ColorImage, Pos2, Rect, Sense, TextureHandle, Vec2, ViewportBuilder,
    ViewportId, epaint::Mesh,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

use crate::theme::{self, fade};
use crate::{Brim, ui};

/// What the keys asked for.
pub enum Key {
    Open { back: bool },
    Step(i32),
    Choose,
    Cancel,
    /// The Windows key was pressed and let go on its own.
    Start,
    /// Win+1 to Win+0: the bar's app at that place, from 0.
    App(usize),
}

static ON: AtomicBool = AtomicBool::new(false);
/// The switcher is up: the hook takes Esc, Enter and the arrows too.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static TX: OnceLock<(Sender<Key>, egui::Context)> = OnceLock::new();
static RX: Mutex<Option<Receiver<Key>>> = Mutex::new(None);
/// The Windows key opens Brim's Start.
static START: AtomicBool = AtomicBool::new(false);
/// Win+1 to Win+0 open the apps on Brim's taskbar.
static NUMBERS: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
/// No other key went down while the Windows key was held.
static WIN_ALONE: AtomicBool = AtomicBool::new(false);
/// Marks keys Brim sends itself, so the hook lets them by.
const OWN: usize = 0x4272_696D;

/// Turn Brim's Alt+Tab on or off; the hook is set up the first time it's on.
pub fn set_on(on: bool, ctx: &egui::Context) {
    ON.store(on, Ordering::Relaxed);
    if !on {
        ACTIVE.store(false, Ordering::Relaxed);
        return;
    }
    start_hook(ctx);
}

/// Let the Windows key open Brim's Start, or leave it to Windows.
pub fn set_start(on: bool, ctx: &egui::Context) {
    START.store(on, Ordering::Relaxed);
    if on {
        start_hook(ctx);
    }
}

/// Let Win+1 to Win+0 open the apps on Brim's taskbar, or leave them to Windows.
pub fn set_numbers(on: bool, ctx: &egui::Context) {
    NUMBERS.store(on, Ordering::Relaxed);
    if on {
        start_hook(ctx);
    }
}

fn start_hook(ctx: &egui::Context) {
    if TX.get().is_none() {
        let (tx, rx) = channel();
        let _ = TX.set((tx, ctx.clone()));
        *RX.lock().unwrap() = Some(rx);
        std::thread::spawn(hook_thread);
    }
}

fn send(k: Key) {
    if let Some((tx, ctx)) = TX.get() {
        let _ = tx.send(k);
        ctx.request_repaint();
    }
}

fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

/// Press and let go of the unassigned key, marked as Brim's own.
fn mask_key() {
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0xE8),
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                dwExtraInfo: OWN,
                ..Default::default()
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], size_of::<INPUT>() as i32);
    }
}

/// Windows opens its Start when the Windows key is let go on its own: Brim
/// takes the real release and sends its own with an unassigned key before it.
fn masked_win_up(vk: VIRTUAL_KEY) {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                dwExtraInfo: OWN,
                ..Default::default()
            },
        },
    };
    let keys = [
        key(VIRTUAL_KEY(0xE8), false),
        key(VIRTUAL_KEY(0xE8), true),
        key(vk, true),
    ];
    unsafe {
        SendInput(&keys, size_of::<INPUT>() as i32);
    }
}

/// Press and let go of an unassigned key, so letting go of Alt doesn't open the
/// front window's menu bar, and so Windows lets Brim bring a window forward.
fn quiet_key() {
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0xE8),
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], size_of::<INPUT>() as i32);
    }
}

fn hook_thread() {
    unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        let on = ON.load(Ordering::Relaxed);
        let start = START.load(Ordering::Relaxed);
        let numbers = NUMBERS.load(Ordering::Relaxed);
        if code == HC_ACTION as i32 && (start || numbers) {
            let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            let up = k.flags.0 & LLKHF_UP.0 != 0;
            if k.dwExtraInfo != OWN {
                if vk == VK_LWIN || vk == VK_RWIN {
                    if !up {
                        if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                            WIN_ALONE.store(true, Ordering::Relaxed);
                        }
                    } else {
                        WIN_DOWN.store(false, Ordering::Relaxed);
                        if WIN_ALONE.swap(false, Ordering::Relaxed) && start {
                            masked_win_up(vk);
                            send(Key::Start);
                            return LRESULT(1);
                        }
                    }
                } else if numbers
                    && (0x30..=0x39).contains(&k.vkCode)
                    && (held(VK_LWIN) || held(VK_RWIN))
                    && !held(VK_SHIFT)
                    && !held(VK_CONTROL)
                    && !held(VK_MENU)
                {
                    WIN_ALONE.store(false, Ordering::Relaxed);
                    if !up {
                        // So Windows sees a Windows-key shortcut and doesn't open its Start.
                        mask_key();
                        send(Key::App((k.vkCode as usize + 9 - 0x30) % 10));
                    }
                    return LRESULT(1);
                } else if !up {
                    WIN_ALONE.store(false, Ordering::Relaxed);
                }
            }
        }
        if code == HC_ACTION as i32 && on {
            let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
            // Only Brim's own helper key is skipped; other sent keys (the phone remote) count.
            let injected = k.vkCode == 0xE8;
            let up = k.flags.0 & LLKHF_UP.0 != 0;
            let alt = k.flags.0 & LLKHF_ALTDOWN.0 != 0;
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            let active = ACTIVE.load(Ordering::Relaxed);
            if !injected {
                if vk == VK_TAB && alt && !held(VK_CONTROL) && !held(VK_LWIN) && !held(VK_RWIN) {
                    if !up {
                        let back = held(VK_SHIFT);
                        if active {
                            send(Key::Step(if back { -1 } else { 1 }));
                        } else {
                            ACTIVE.store(true, Ordering::Relaxed);
                            send(Key::Open { back });
                        }
                    }
                    return LRESULT(1);
                }
                if active {
                    let step = match vk {
                        VK_LEFT | VK_UP => Some(-1),
                        VK_RIGHT | VK_DOWN => Some(1),
                        _ => None,
                    };
                    if let Some(s) = step {
                        if !up {
                            send(Key::Step(s));
                        }
                        return LRESULT(1);
                    }
                    if vk == VK_ESCAPE || vk == VK_RETURN {
                        if !up {
                            ACTIVE.store(false, Ordering::Relaxed);
                            send(if vk == VK_ESCAPE {
                                Key::Cancel
                            } else {
                                Key::Choose
                            });
                        }
                        return LRESULT(1);
                    }
                    if up && (vk == VK_MENU || vk == VK_LMENU || vk == VK_RMENU) {
                        // Let Alt's release through, or Windows would think it still held.
                        ACTIVE.store(false, Ordering::Relaxed);
                        send(Key::Choose);
                    }
                }
            }
        }
        unsafe { CallNextHookEx(None, code, w, l) }
    }
    unsafe {
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).is_err() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

/// One window in the switcher.
pub struct Win {
    hwnd: isize,
    title: String,
    /// Width over height of the window, for its card.
    aspect: f32,
    tex: Option<TextureHandle>,
}

/// The switcher while it's up.
pub struct Switcher {
    wins: Vec<Win>,
    /// The chosen window, counted without wrapping (the ring turns on and on).
    sel: i32,
    /// Where the animation is, chasing `sel`.
    pos: f32,
    pics: Receiver<(usize, ColorImage)>,
    last: Instant,
}

/// The windows Alt+Tab offers, front to back: shown, top-level, not tool
/// windows, not hidden by Windows (cloaked), titled, and not Brim's own.
pub(crate) fn windows_now() -> Vec<(isize, String, f32)> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<(isize, String, f32)>) };
        unsafe {
            if !IsWindowVisible(h).as_bool()
                || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())
                || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                h,
                windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                4,
            );
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(h, &mut buf);
            let mut class = [0u16; 64];
            let cn = GetClassNameW(h, &mut class);
            let class = String::from_utf16_lossy(&class[..cn.max(0) as usize]);
            if cloaked != 0 || pid == std::process::id() || n <= 0 || class == "Progman" {
                return true.into();
            }
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            let aspect = if IsIconic(h).as_bool() || r.bottom <= r.top {
                16.0 / 10.0
            } else {
                (r.right - r.left) as f32 / (r.bottom - r.top) as f32
            };
            out.push((
                h.0 as isize,
                String::from_utf16_lossy(&buf[..n as usize]),
                aspect,
            ));
        }
        true.into()
    }
    let mut out = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// The window as Windows draws it, at most 640 px wide; None if it's minimized.
pub(crate) fn picture(h: isize) -> Option<ColorImage> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    let hwnd = HWND(h as *mut _);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let (w, ht) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || ht <= 0 || w > 16384 || ht > 16384 {
            return None;
        }
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, ht);
        let old = SelectObject(mem, bmp.into());
        // 2 = PW_RENDERFULLCONTENT: windows drawn by the GPU come out too.
        let ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(2)).as_bool();
        SelectObject(mem, old);
        let mut bgra = vec![0u8; (w * ht * 4) as usize];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -ht,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let rows = GetDIBits(
            mem,
            bmp,
            0,
            ht as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok || rows != ht {
            return None;
        }
        let k = (w as usize).div_ceil(640).max(1);
        let (rgba, sw, sh) = crate::backdrop::shrink(&bgra, w as usize, ht as usize, k);
        Some(ColorImage::from_rgba_unmultiplied([sw, sh], &rgba))
    }
}

/// Bring the window forward, restoring it if it's minimized.
pub(crate) fn activate(h: isize) {
    let hwnd = HWND(h as *mut _);
    quiet_key();
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Where a card sits: its four corners (top-left, top-right, bottom-right,
/// bottom-left), how see-through it is, and its depth (bigger is nearer).
struct Place {
    corners: [Pos2; 4],
    alpha: f32,
    depth: f32,
}

/// The layout of card `i` of `n` while the switcher is at `pos`, for `style`
/// (0 ring, 1 fan, 2 flip). `size` is the front card's size.
fn place(
    style: u8,
    i: usize,
    n: usize,
    pos: f32,
    c: Pos2,
    size: Vec2,
    screen: Vec2,
) -> Option<Place> {
    let rect = |center: Pos2, s: Vec2| {
        let r = Rect::from_center_size(center, s);
        [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
    };
    match style {
        // Ring: the cards on a flat circle seen from a little above; the chosen one in front.
        0 => {
            let n = n.max(1) as f32;
            let a = (i as f32 - pos) / n * std::f32::consts::TAU;
            let z = a.cos(); // 1 in front, -1 at the back
            let near = (z + 1.0) / 2.0;
            let scale = 0.45 + 0.55 * near;
            let radius = (screen.x * 0.34).min(size.x * 1.6);
            let center = Pos2::new(c.x + a.sin() * radius, c.y - (1.0 - near) * size.y * 0.55);
            Some(Place {
                corners: rect(center, size * scale),
                alpha: 0.35 + 0.65 * near,
                depth: z,
            })
        }
        // Fan: cards spread like a hand of cards from a point below the middle.
        1 => {
            let k = i as f32 - pos;
            if k.abs() > 6.5 {
                return None;
            }
            let angle = k * 11f32.to_radians();
            let pivot = Pos2::new(c.x, c.y + size.y * 1.9);
            let lift = (1.0 - k.abs().min(1.0)) * size.y * 0.12;
            let (sin, cos) = angle.sin_cos();
            let corners = rect(Pos2::new(c.x, c.y - lift), size * 0.9).map(|p| {
                let d = p - pivot;
                pivot + Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
            });
            Some(Place {
                corners,
                alpha: 1.0 - (k.abs() / 7.0),
                depth: -k.abs(),
            })
        }
        // Flip 3D: a stack of tilted cards going back up and to the right; ones
        // already passed slide off the front and fade.
        _ => {
            let k = i as f32 - pos;
            if !(-1.0..=7.0).contains(&k) {
                return None;
            }
            let scale = 1.0 - k.max(0.0) * 0.07;
            let center = Pos2::new(
                c.x - size.x * 0.12 + k * size.x * 0.11,
                c.y + size.y * 0.08 - k * size.y * 0.13 + k.min(0.0).abs() * size.y * 0.6,
            );
            let s = size * scale;
            // Turned about its upright middle: the far (right) edge looks shorter.
            let near_h = s.y;
            let far_h = s.y * 0.8;
            let w = s.x * 0.86;
            let l = center.x - w / 2.0;
            let r = center.x + w / 2.0;
            let corners = [
                Pos2::new(l, center.y - near_h / 2.0),
                Pos2::new(r, center.y - far_h / 2.0),
                Pos2::new(r, center.y + far_h / 2.0),
                Pos2::new(l, center.y + near_h / 2.0),
            ];
            Some(Place {
                corners,
                alpha: if k < 0.0 { 1.0 + k } else { 1.0 - k / 8.0 },
                depth: -k,
            })
        }
    }
}

/// Is `p` inside the four-cornered shape (convex, in order)?
fn inside(c: &[Pos2; 4], p: Pos2) -> bool {
    let side = |a: Pos2, b: Pos2| (b - a).x * (p - a).y - (b - a).y * (p - a).x;
    let s: Vec<f32> = (0..4).map(|i| side(c[i], c[(i + 1) % 4])).collect();
    s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
}

impl Brim {
    /// Read the keys and show, move or finish the switcher.
    pub(crate) fn alt_tab(&mut self, ctx: &egui::Context) {
        set_on(self.store.settings.alttab_on, ctx);
        set_start(self.store.settings.brim_start, ctx);
        let s = &self.store.settings;
        set_numbers(s.brim_taskbar && s.win_numbers, ctx);
        let keys: Vec<Key> = RX
            .lock()
            .unwrap()
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for k in keys {
            match k {
                Key::Open { back } => {
                    // Sent from here, not the hook: a hook that sends keys can run past
                    // Windows' time limit, and then Windows acts on the key itself.
                    quiet_key();
                    let found = windows_now();
                    let (tx, rx) = channel();
                    let hs: Vec<isize> = found.iter().map(|w| w.0).collect();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        for (i, h) in hs.into_iter().enumerate() {
                            if let Some(img) = picture(h) {
                                if tx.send((i, img)).is_err() {
                                    return;
                                }
                                ctx2.request_repaint();
                            }
                        }
                    });
                    let n = found.len() as i32;
                    // The window behind the front one, as Windows' Alt+Tab starts.
                    let sel = if n < 2 {
                        0
                    } else if back {
                        n - 1
                    } else {
                        1
                    };
                    self.switcher = Some(Switcher {
                        wins: found
                            .into_iter()
                            .map(|(hwnd, title, aspect)| Win {
                                hwnd,
                                title,
                                aspect,
                                tex: None,
                            })
                            .collect(),
                        sel,
                        pos: 0.0,
                        pics: rx,
                        last: Instant::now(),
                    });
                }
                Key::Step(s) => {
                    if let Some(sw) = &mut self.switcher {
                        let n = sw.wins.len() as i32;
                        if self.store.settings.alttab_style == 0 || n == 0 {
                            sw.sel += s;
                        } else {
                            sw.sel = (sw.sel + s).rem_euclid(n);
                        }
                    }
                }
                Key::Choose => {
                    if let Some(sw) = self.switcher.take() {
                        let n = sw.wins.len() as i32;
                        if n > 0 {
                            activate(sw.wins[sw.sel.rem_euclid(n) as usize].hwnd);
                        }
                    }
                }
                Key::Cancel => self.switcher = None,
                Key::Start => self.toggle_start(ctx),
                Key::App(n) => self.bar_key(n),
            }
        }
        if self.switcher.is_some() {
            self.switcher_window(ctx);
        }
    }

    fn switcher_window(&mut self, ctx: &egui::Context) {
        let style = self.store.settings.alttab_style;
        let builder = ViewportBuilder::default()
            .with_title("Brim switcher")
            .with_decorations(false)
            .with_fullscreen(true)
            .with_always_on_top()
            .with_taskbar(false);
        let mut picked = None;
        ctx.show_viewport_immediate(
            ViewportId::from_hash_of("brim-switcher"),
            builder,
            |ui, _| {
                let Some(sw) = &mut self.switcher else { return };
                for (i, img) in sw.pics.try_iter() {
                    if let Some(w) = sw.wins.get_mut(i) {
                        w.tex = Some(ui.ctx().load_texture(
                            format!("switch-{i}"),
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
                let full = ui.max_rect();
                let p = ui.painter().clone();
                p.rect_filled(full, 0.0, Color32::from_rgb(10, 10, 12));
                let n = sw.wins.len();
                if n == 0 {
                    p.text(
                        full.center(),
                        Align2::CENTER_CENTER,
                        "No windows to switch to",
                        theme::semibold(20.0),
                        fade(Color32::WHITE, 0.7),
                    );
                    return;
                }
                // Glide towards the chosen window, the same pace at any frame rate.
                let dt = sw.last.elapsed().as_secs_f32().min(0.1);
                sw.last = Instant::now();
                let goal = sw.sel as f32;
                sw.pos += (goal - sw.pos) * (1.0 - (-dt * 14.0).exp());
                if (goal - sw.pos).abs() > 0.001 {
                    ui.ctx().request_repaint();
                } else {
                    sw.pos = goal;
                }
                let c = full.center() - Vec2::new(0.0, full.height() * 0.04);
                let h = (full.height() * 0.42).min(full.width() * 0.26);
                let mut cards: Vec<(usize, Place)> = (0..n)
                    .filter_map(|i| {
                        // The ring counts on past n; the others stay within it.
                        let (i_pos, pos) = if style == 0 {
                            (i as f32, sw.pos.rem_euclid(n as f32))
                        } else {
                            (i as f32, sw.pos)
                        };
                        let size = Vec2::new(h * sw.wins[i].aspect.clamp(0.6, 2.4), h);
                        place(style, i_pos as usize, n, pos, c, size, full.size()).map(|pl| (i, pl))
                    })
                    .collect();
                cards.sort_by(|a, b| a.1.depth.total_cmp(&b.1.depth));
                let chosen = sw.sel.rem_euclid(n as i32) as usize;
                let click = ui.allocate_rect(full, Sense::click());
                for (i, pl) in &cards {
                    let tint = fade(Color32::WHITE, pl.alpha.clamp(0.0, 1.0));
                    match &sw.wins[*i].tex {
                        Some(tex) => {
                            let mut m = Mesh::with_texture(tex.id());
                            let uv = [
                                Pos2::new(0.0, 0.0),
                                Pos2::new(1.0, 0.0),
                                Pos2::new(1.0, 1.0),
                                Pos2::new(0.0, 1.0),
                            ];
                            for k in 0..4 {
                                m.vertices.push(egui::epaint::Vertex {
                                    pos: pl.corners[k],
                                    uv: uv[k],
                                    color: tint,
                                });
                            }
                            m.add_triangle(0, 1, 2);
                            m.add_triangle(0, 2, 3);
                            p.add(m);
                        }
                        None => {
                            p.add(egui::Shape::convex_polygon(
                                pl.corners.to_vec(),
                                fade(Color32::from_rgb(38, 38, 44), pl.alpha),
                                egui::Stroke::NONE,
                            ));
                            let mid = Pos2::new(
                                pl.corners.iter().map(|q| q.x).sum::<f32>() / 4.0,
                                pl.corners.iter().map(|q| q.y).sum::<f32>() / 4.0,
                            );
                            ui::text(
                                &p,
                                mid,
                                Align2::CENTER_CENTER,
                                &sw.wins[*i].title,
                                theme::semibold(13.0),
                                fade(Color32::WHITE, 0.7 * pl.alpha),
                                200.0,
                            );
                        }
                    }
                    if *i == chosen {
                        let mut ring = pl.corners.to_vec();
                        ring.push(pl.corners[0]);
                        p.add(egui::Shape::line(
                            ring,
                            egui::Stroke::new(2.5, fade(Color32::WHITE, 0.9 * pl.alpha)),
                        ));
                    }
                }
                // Title of the chosen window under the cards.
                ui::text(
                    &p,
                    Pos2::new(full.center().x, full.bottom() - full.height() * 0.12),
                    Align2::CENTER_CENTER,
                    &sw.wins[chosen].title,
                    theme::semibold(18.0),
                    Color32::WHITE,
                    full.width() * 0.6,
                );
                if click.clicked()
                    && let Some(at) = click.interact_pointer_pos()
                {
                    // The nearest card under the pointer; a click on nothing stays put.
                    picked = cards
                        .iter()
                        .rev()
                        .find(|(_, pl)| inside(&pl.corners, at))
                        .map(|(i, _)| *i);
                }
            },
        );
        if let Some(i) = picked {
            ACTIVE.store(false, Ordering::Relaxed);
            if let Some(sw) = self.switcher.take()
                && let Some(w) = sw.wins.get(i)
            {
                activate(w.hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_card_is_in_front() {
        let c = Pos2::new(960.0, 500.0);
        let size = Vec2::new(500.0, 300.0);
        let screen = Vec2::new(1920.0, 1080.0);
        for style in 0..3u8 {
            let n = 5;
            let places: Vec<(usize, f32)> = (0..n)
                .filter_map(|i| {
                    place(style, i, n, 2.0, c, size, screen)
                        .filter(|p| p.alpha > 0.01) // passed cards fade out in front
                        .map(|p| (i, p.depth))
                })
                .collect();
            let front = places.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
            assert_eq!(front, 2, "style {style}");
        }
        let sq = [
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(10.0, 10.0),
            Pos2::new(0.0, 10.0),
        ];
        assert!(inside(&sq, Pos2::new(5.0, 5.0)));
        assert!(!inside(&sq, Pos2::new(15.0, 5.0)));
    }
}
