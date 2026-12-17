//! Brim's taskbar: a notch hanging from the bottom of the main screen (or a pill
//! just above it) with Start, pinned and open apps, and the clock.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
    ViewportBuilder, ViewportCommand, ViewportId,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, IsZoomed,
    SW_MINIMIZE, SetWindowLongW, ShowWindow, WS_EX_NOACTIVATE,
};

use crate::icons::{self, Icon};
use crate::images::Source;
use crate::{Brim, sys, taskbar, theme, ui};

pub const TITLE: &str = "Brim taskbar";
const MENU_TITLE: &str = "Brim taskbar menu";
/// Sizes in points at 100%: the bar's height, an app's slot, the clock.
pub(crate) const H: f32 = 48.0;
const SLOT: f32 = 40.0;
const PAD: f32 = 8.0;
const CLOCK_W: f32 = 84.0;
const SONG_W: f32 = 180.0;
const TIMER_W: f32 = 72.0;
/// Wi-Fi and volume; a battery adds its percent.
const QS_W: f32 = 56.0;
/// Island style: the pill's gap above the bottom edge.
pub(crate) const LIFT: f32 = 8.0;
const SHOULDER: f32 = 9.0;
const RADIUS: f32 = 16.0;

/// The menu a right-click on an app opens, `x`/`y` the screen pixel it hangs above.
#[derive(Clone)]
pub(crate) struct BarMenu {
    app: BarApp,
    pinned: bool,
    x: f32,
    y: f32,
}

/// Clicks reach the window, but it never takes the focus from your windows.
pub(crate) fn no_activate(hw: HWND) {
    unsafe {
        let ex = GetWindowLongW(hw, GWL_EXSTYLE);
        SetWindowLongW(hw, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as i32);
    }
}

/// An app on the bar: its program file and its windows, front first.
#[derive(Clone, Default)]
pub(crate) struct BarApp {
    pub exe: String,
    pub windows: Vec<isize>,
}

/// Running apps, keeping the order they first appeared in (as Windows' taskbar does).
fn merge(old: &[BarApp], now: Vec<BarApp>) -> Vec<BarApp> {
    let mut now = now;
    let mut out: Vec<BarApp> = old
        .iter()
        .filter_map(|o| {
            let i = now
                .iter()
                .position(|n| n.exe.eq_ignore_ascii_case(&o.exe))?;
            Some(now.remove(i))
        })
        .collect();
    out.extend(now);
    out
}

/// Pins first, in pin order (with their windows if running), then the rest.
fn shown(pins: &[String], running: &[BarApp]) -> Vec<(BarApp, bool)> {
    let mut out: Vec<(BarApp, bool)> = pins
        .iter()
        .map(|p| {
            let run = running.iter().find(|a| a.exe.eq_ignore_ascii_case(p));
            (
                run.cloned().unwrap_or(BarApp {
                    exe: p.clone(),
                    windows: vec![],
                }),
                true,
            )
        })
        .collect();
    for a in running {
        if !pins.iter().any(|p| p.eq_ignore_ascii_case(&a.exe)) {
            out.push((a.clone(), false));
        }
    }
    out
}

pub(crate) fn name_of(exe: &str) -> String {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let mut c = stem.chars();
    c.next()
        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Where a bar is: which screens are covered, its strip, whether it was brought back.
#[derive(Default)]
pub(crate) struct BarScreen {
    placed: Option<[i32; 4]>,
    appbar: Option<isize>,
    revealed: bool,
}

/// Each bar's window title (Brim finds its windows by title).
fn bar_title(si: usize) -> String {
    if si == 0 {
        TITLE.to_string()
    } else {
        format!("{TITLE} {}", si + 1)
    }
}

fn center_of(h: isize) -> Option<(i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(h as *mut _), &mut r) }.ok()?;
    Some(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
}

/// The screen (index into `screens`) a window is on; minimized windows and
/// ones off every screen count as the main screen's.
fn screen_of(center: Option<(i32, i32)>, screens: &[[i32; 4]]) -> usize {
    center
        .and_then(|(x, y)| {
            screens
                .iter()
                .position(|m| x >= m[0] && x < m[2] && y >= m[1] && y < m[3])
        })
        .unwrap_or(0)
}

/// The running apps, with only their windows on screen `si`; apps left with none go.
fn on_screen(apps: &[BarApp], screens: &[[i32; 4]], si: usize) -> Vec<BarApp> {
    apps.iter()
        .filter_map(|a| {
            let windows: Vec<isize> = a
                .windows
                .iter()
                .copied()
                .filter(|h| screen_of(center_of(*h), screens) == si)
                .collect();
            (!windows.is_empty()).then(|| BarApp {
                exe: a.exe.clone(),
                windows,
            })
        })
        .collect()
}

/// Centre a window on the screen `to` (keeping its size).
fn move_to(h: isize, to: [i32; 4]) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    let hwnd = HWND(h as *mut _);
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) }.is_err() {
        return;
    }
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    if cx >= to[0] && cx < to[2] && cy >= to[1] && cy < to[3] {
        return; // already there
    }
    let (w, ht) = (r.right - r.left, r.bottom - r.top);
    let x = (to[0] + to[2]) / 2 - w / 2;
    let y = ((to[1] + to[3]) / 2 - ht / 2).max(to[1]);
    let _ = unsafe {
        SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
    };
}

/// How far (in slots) from the pointer icons still grow, and the room that takes.
const DOCK_REACH: f32 = 2.5;

/// How much an icon `d` slots from the pointer grows: all of it right under, none at the reach.
fn dock_falloff(d: f32) -> f32 {
    if d >= DOCK_REACH {
        0.0
    } else {
        0.5 + 0.5 * (std::f32::consts::PI * d / DOCK_REACH).cos()
    }
}

/// A maximized or full-screen window in front on the screen `m` (left, top, right, bottom).
fn covered(fg: HWND, m: [i32; 4]) -> bool {
    let mut r = RECT::default();
    if fg.0.is_null() || unsafe { GetWindowRect(fg, &mut r) }.is_err() {
        return false;
    }
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    if cx < m[0] || cx >= m[2] || cy < m[1] || cy >= m[3] {
        return false;
    }
    let full = r.left <= m[0] && r.top <= m[1] && r.right >= m[2] && r.bottom >= m[3];
    if !full {
        return unsafe { IsZoomed(fg) }.as_bool();
    }
    // The desktop covers the screen too.
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(fg, &mut class) } as usize;
    let class = String::from_utf16_lossy(&class[..n]);
    class != "Progman" && class != "WorkerW"
}

/// The concave shoulders beside a notch that sits on the screen's edge
/// (`side` 0 bottom, 1 left, 2 right).
fn edge_shoulders(rect: Rect, size: f32, color: Color32, side: u8) -> Shape {
    let mut mesh = egui::Mesh::default();
    let corners = match side {
        0 => [(rect.left_bottom(), -1.0), (rect.right_bottom(), 1.0)],
        1 => [(rect.left_top(), -1.0), (rect.left_bottom(), 1.0)],
        _ => [(rect.right_top(), -1.0), (rect.right_bottom(), 1.0)],
    };
    for (corner, dir) in corners {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, color);
        // The arc's x runs along the edge, its y rises off it.
        let arc = ui::shoulder_arc(Pos2::ZERO, size, dir);
        for p in &arc {
            let off = match side {
                0 => Vec2::new(p.x, -p.y),
                1 => Vec2::new(p.y, p.x),
                _ => Vec2::new(-p.y, p.x),
            };
            mesh.colored_vertex(corner + off, color);
        }
        for i in 1..arc.len() as u32 {
            mesh.add_triangle(base, base + i, base + i + 1);
        }
    }
    Shape::mesh(mesh)
}

/// Where a popup `w`×`h` opens from the bar on `side` (0 bottom, 1 left, 2 right):
/// beside the point `at` on the bar's inner edge, `gap` away, kept on screen `m`.
pub(crate) fn beside(at: Pos2, w: f32, h: f32, gap: f32, side: u8, m: [i32; 4]) -> Pos2 {
    let (l, t, r, b) = (m[0] as f32 + 8.0, m[1] as f32 + 8.0, m[2] as f32 - 8.0, m[3] as f32 - 8.0);
    let across = |c: f32, len: f32, lo: f32, hi: f32| (c - len / 2.0).max(lo).min(hi - len);
    match side {
        0 => Pos2::new(across(at.x, w, l, r), at.y - h - gap),
        1 => Pos2::new(at.x + gap, across(at.y, h, t, b)),
        _ => Pos2::new(at.x - w - gap, across(at.y, h, t, b)),
    }
}

/// The screen holding a point, or the main screen.
pub(crate) fn screen_at(p: Pos2) -> [i32; 4] {
    let all = sys::monitors();
    let c = Some((p.x as i32, p.y as i32));
    all.get(screen_of(c, &all)).copied().unwrap_or([0, 0, 1920, 1080])
}

/// The point on a bar's inner edge (window rect `k`) level with `c` (window pixels).
fn inner_edge(k: [i32; 4], c: Pos2, side: u8) -> Pos2 {
    let (x, y) = (k[0] as f32, k[1] as f32);
    match side {
        0 => Pos2::new(x + c.x, y),
        1 => Pos2::new(x + k[2] as f32, y + c.y),
        _ => Pos2::new(x, y + c.y),
    }
}

/// One tray icon's place along the bar.
const TRAY_SLOT: f32 = 26.0;
const TRAY_TITLE: &str = "Brim hidden icons";

fn tray_key(t: &crate::notify_area::TrayIcon) -> String {
    format!("tray:{}:{}", t.hwnd, t.id)
}

/// Brim's own Start mark: four rounded squares.
fn start_mark(p: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let s = size * 0.46;
    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let at = c + Vec2::new(dx, dy) * (size * 0.27);
        p.rect_filled(Rect::from_center_size(at, Vec2::splat(s)), s * 0.28, color);
    }
}

impl Brim {
    pub(crate) fn taskbar_bar(&mut self, ctx: &egui::Context) {
        let keep = std::env::var("BRIM_KEEP_TASKBAR").is_ok();
        let screens: Vec<[i32; 4]> = if self.store.settings.bar_every_screen {
            sys::monitors()
        } else {
            sys::monitors().into_iter().take(1).collect()
        };
        let n = if self.store.settings.brim_taskbar { screens.len() } else { 0 };
        // Screens that lost their bar (turned off, unplugged) give their strip back.
        for b in self.bar_screens.drain(n.min(self.bar_screens.len())..) {
            if let Some(h) = b.appbar {
                taskbar::appbar_remove(h);
            }
        }
        if n == 0 {
            crate::notify_area::stop();
            return;
        }
        crate::notify_area::start();
        self.bar_screens.resize_with(n, BarScreen::default);
        if self
            .bar_checked
            .is_none_or(|t| t.elapsed() > Duration::from_millis(700))
        {
            self.bar_checked = Some(Instant::now());
            let mut now: Vec<BarApp> = Vec::new();
            for (h, _, _) in crate::alttab::windows_now() {
                let Some(exe) = sys::window_exe(HWND(h as *mut _)) else {
                    continue;
                };
                match now.iter_mut().find(|a| a.exe.eq_ignore_ascii_case(&exe)) {
                    Some(a) => a.windows.push(h),
                    None => now.push(BarApp {
                        exe,
                        windows: vec![h],
                    }),
                }
            }
            // An app started from another screen's bar: move its new window there.
            if let Some((exe, to, t)) = self.bar_launch.clone() {
                let old: Vec<isize> = self.bar_apps.iter().flat_map(|a| a.windows.clone()).collect();
                let new = now
                    .iter()
                    .filter(|a| a.exe.eq_ignore_ascii_case(&exe))
                    .flat_map(|a| a.windows.iter())
                    .find(|h| !old.contains(h));
                if let Some(h) = new {
                    move_to(*h, to);
                    self.bar_launch = None;
                } else if t.elapsed() > Duration::from_secs(10) {
                    self.bar_launch = None;
                }
            }
            self.bar_apps = merge(&self.bar_apps, now);
            // Tray icons Windows shows on its taskbar (Other system tray icons).
            let promoted = crate::notify_area::promoted();
            self.bar_tray_shown = crate::notify_area::ICONS
                .lock()
                .unwrap()
                .iter()
                .filter(|i| {
                    sys::window_exe(HWND(i.hwnd as *mut _)).is_some_and(|e| {
                        promoted.contains(&crate::notify_area::file_name(&e))
                    })
                })
                .map(|i| i.hwnd)
                .collect();
            if !keep {
                taskbar::keep_hidden();
            }
            // Something moved the bar (Windows does, around its own taskbar): place it again.
            for si in 0..n {
                if let Some(k) = self.bar_screens[si].placed
                    && let Some(hw) = sys::own_window_titled(&bar_title(si))
                {
                    let mut r = RECT::default();
                    let _ = unsafe { GetWindowRect(hw, &mut r) };
                    let at = [r.left, r.top, r.right - r.left, r.bottom - r.top];
                    if at.iter().zip(k).any(|(a, b)| (a - b).abs() > 2) {
                        self.bar_screens[si].placed = None;
                    }
                }
            }
        }
        // The app in front before the bar was clicked (a click makes Brim the front).
        let fg = unsafe { GetForegroundWindow() };
        if self
            .bar_apps
            .iter()
            .any(|a| a.windows.contains(&(fg.0 as isize)))
        {
            self.bar_front = Some(fg.0 as isize);
        }
        let mut over = None;
        for (si, scr) in screens.iter().take(n).enumerate() {
            if let Some(o) = self.bar_on(ctx, si, *scr, keep) {
                over = Some(o);
            }
        }
        self.bar_hover_ui(ctx, over);
        self.tray_flyout_ui(ctx);
    }

    /// Give back every bar's strip of screen (on quit).
    pub(crate) fn bar_release(&mut self) {
        crate::notify_area::stop();
        for b in self.bar_screens.drain(..) {
            if let Some(h) = b.appbar {
                taskbar::appbar_remove(h);
            }
        }
    }

    /// One screen's bar (`si` 0 is the main screen). Returns the app under the
    /// pointer, with its slot's centre and the bar's top in screen pixels.
    fn bar_on(
        &mut self,
        ctx: &egui::Context,
        si: usize,
        scr: [i32; 4],
        keep: bool,
    ) -> Option<(BarApp, f32, f32)> {
        let fg = unsafe { GetForegroundWindow() };
        let title = bar_title(si);
        // 0 along the bottom, 1 down the left side, 2 down the right side.
        let side = self.store.settings.bar_position.min(2);
        let vert = side != 0;
        // Hide over maximized windows: no strip kept for the bar, and it steps aside
        // while one is in front, until the pointer reaches the screen's edge.
        let hide_max = self.store.settings.bar_hide_max;
        if hide_max {
            if let Some(h) = self.bar_screens[si].appbar.take() {
                taskbar::appbar_remove(h);
            }
        } else if self.bar_screens[si].appbar.is_none() && !keep {
            self.bar_screens[si].placed = None; // place it again, keeping its strip
        }
        if hide_max {
            let m = scr;
            let at = sys::cursor_pos()
                .filter(|&(x, y)| x >= m[0] && x < m[2] && y >= m[1] && y < m[3]);
            // How far the pointer is from the bar's edge of the screen.
            let gap = |(x, y): (i32, i32)| match side {
                0 => m[3] - 1 - y,
                1 => x - m[0],
                _ => m[2] - 1 - x,
            };
            let band = ((H + LIFT) * ctx.pixels_per_point() / ctx.zoom_factor()) as i32;
            if at.is_some_and(|c| gap(c) <= 0) {
                self.bar_screens[si].revealed = true;
            } else if !at.is_some_and(|c| gap(c) <= band + 8) {
                self.bar_screens[si].revealed = false;
            }
            if !self.bar_screens[si].revealed && covered(fg, m) {
                self.bar_screens[si].placed = None;
                ctx.request_repaint_after(Duration::from_millis(150));
                return None;
            }
            ctx.request_repaint_after(Duration::from_millis(400));
        }

        // Each screen's own apps: only windows on this screen (pins on every bar).
        let own = self.store.settings.bar_every_screen && self.store.settings.bar_own_apps;
        let apps = if own {
            let all = sys::monitors();
            shown(&self.store.settings.bar_pins, &on_screen(&self.bar_apps, &all, si))
        } else {
            shown(&self.store.settings.bar_pins, &self.bar_apps)
        };
        let island = self.store.settings.bar_style == 1;
        let k = 1.0 / ctx.zoom_factor(); // the island's zoom mustn't size the bar
        // The song, the focus timer and the quick-settings group, between the apps and the clock.
        let song = {
            let m = self.media.lock().unwrap();
            m.available
                .then(|| (m.title.clone(), m.artist.clone(), m.playing))
        };
        let timer = (self.focus.phase != crate::FocusPhase::Idle)
            .then(|| (self.focus.left().as_secs(), self.focus.running()));
        let (wifi, sound) = {
            let a = self.audio.snapshot();
            let h = self.hw.state.lock().unwrap();
            (h.wifi, !(a.muted || a.volume < 0.005))
        };
        let bat = self
            .watch
            .battery
            .load(std::sync::atomic::Ordering::Relaxed);
        let bat = (bat & 1 << 9 != 0).then_some(((bat & 0xFF) as u8, bat & 1 << 8 != 0));
        // The tray, on the main screen's bar: its icons, the rest behind the arrow.
        let tray: Vec<crate::notify_area::TrayIcon> = if si == 0 {
            crate::notify_area::ICONS
                .lock()
                .unwrap()
                .iter()
                .filter(|i| !i.hidden)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let rev = crate::notify_area::REV.load(std::sync::atomic::Ordering::Relaxed);
        if si == 0 && rev != self.bar_tray_rev {
            self.bar_tray_rev = rev;
            for t in &tray {
                if let Some(img) = &t.icon {
                    let _ = self.images.set(ctx, &tray_key(t), (**img).clone());
                }
            }
        }
        let all = self.store.settings.bar_tray_all;
        let (tray_on, tray_off): (Vec<_>, Vec<_>) = tray
            .into_iter()
            .partition(|t| all || self.bar_tray_shown.contains(&t.hwnd));
        if tray_off.is_empty() {
            self.bar_tray_open = None;
        }
        let tray_l = if tray_on.is_empty() && tray_off.is_empty() {
            0.0
        } else {
            TRAY_SLOT * (tray_on.len() + usize::from(!tray_off.is_empty())) as f32 + 6.0
        };
        // Each part's length along the bar; down a side they stack, narrower.
        let (song_l, timer_l, qs_l, clock_l) = if vert {
            (44.0, 52.0, if bat.is_some() { 70.0 } else { 52.0 }, 44.0)
        } else {
            (SONG_W, TIMER_W, QS_W + if bat.is_some() { 34.0 } else { 0.0 }, CLOCK_W)
        };
        let song_l = if song.is_some() { song_l } else { 0.0 };
        let timer_l = if timer.is_some() { timer_l } else { 0.0 };
        let body_len =
            PAD * 2.0 + SLOT * (apps.len() + 1) as f32 + PAD + song_l + timer_l + tray_l + qs_l + clock_l;
        let margin = if island { 0.0 } else { SHOULDER };
        // Dock effect: room kept at the ends for icons that grow, so the window never moves.
        let grow = if self.store.settings.dock_effect {
            self.store.settings.dock_size.clamp(100, 160) as f32 / 100.0 - 1.0
        } else {
            0.0
        };
        let spare = SLOT * grow * (DOCK_REACH + 0.5);
        let len = body_len + margin * 2.0 + spare;
        let size = if vert { Vec2::new(H, len) } else { Vec2::new(len, H) } * k;
        let pal = self.pal();
        let builder = ViewportBuilder::default()
            .with_title(&title)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size);
        let mut clicked: Option<(usize, bool)> = None;
        let mut menu_at = Pos2::ZERO;
        let previews = self.store.settings.bar_previews;
        let mut hover_slot: Option<(usize, Pos2)> = None;
        let mut start = false;
        let (mut song_click, mut timer_click, mut qs_click) = (false, false, false);
        let mut tray_click: Option<(usize, bool, Pos2)> = None;
        let mut arrow_click: Option<Pos2> = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of(("brim-bar", si)), builder, |ui, _| {
            let ctx = ui.ctx().clone();
            let ppp = ctx.pixels_per_point();
            // Centred on its edge of its screen.
            {
                let m = &scr;
                let lift = if island { LIFT * k * ppp } else { 0.0 };
                let w = size.x * ppp;
                let h = size.y * ppp;
                let (x, y) = match side {
                    0 => ((m[0] + m[2]) as f32 / 2.0 - w / 2.0, m[3] as f32 - h - lift),
                    1 => (m[0] as f32 + lift, (m[1] + m[3]) as f32 / 2.0 - h / 2.0),
                    _ => (m[2] as f32 - w - lift, (m[1] + m[3]) as f32 / 2.0 - h / 2.0),
                };
                let key = [x as i32, y as i32, w as i32, h as i32];
                if self.bar_screens[si].placed != Some(key) {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y) / ppp));
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                    // Until the window exists (its first frame), try again next time.
                    if let Some(hw) = sys::own_window_titled(&title) {
                        self.bar_screens[si].placed = Some(key);
                        sys::plain_window(hw); // no Windows 11 frame or rounding
                        no_activate(hw); // like Windows' taskbar
                        if !keep && !hide_max {
                            let band = ((if vert { w } else { h }) + lift) as i32;
                            let (strip, edge) = match side {
                                0 => ([m[0], m[3] - band, m[2], m[3]], 3),
                                1 => ([m[0], m[1], m[0] + band, m[3]], 0),
                                _ => ([m[2] - band, m[1], m[2], m[3]], 2),
                            };
                            taskbar::appbar_set(hw, strip, edge);
                            self.bar_screens[si].appbar = Some(hw.0 as isize);
                        }
                    }
                }
            }
            let p = ui.painter().clone();
            let full = ui.max_rect();
            // Along the bar: x across the bottom, y down a side.
            let main = |p: Pos2| if vert { p.y } else { p.x };
            // Each app's size: it grows with the pointer's nearness, measured on the resting layout.
            let rest_start = main(full.center()) - body_len * k / 2.0;
            let pointer = ctx.pointer_hover_pos();
            let near = ctx.animate_bool(
                ui.scope_id().with("bar-dock"),
                grow > 0.0
                    && pointer.is_some_and(|p| {
                        main(p) > rest_start + (PAD + SLOT) * k
                            && main(p) < rest_start + (PAD + SLOT * (apps.len() + 1) as f32) * k
                    }),
            );
            let scales: Vec<f32> = (0..apps.len())
                .map(|i| {
                    let c = rest_start + (PAD + SLOT * (i as f32 + 1.5)) * k;
                    let d = pointer.map_or(f32::MAX, |p| (main(p) - c).abs() / (SLOT * k));
                    1.0 + grow * near * dock_falloff(d)
                })
                .collect();
            let extra = scales.iter().map(|s| (s - 1.0) * SLOT).sum::<f32>() * k;
            let body = Rect::from_center_size(
                full.center(),
                if vert {
                    Vec2::new(full.width(), body_len * k + extra)
                } else {
                    Vec2::new(body_len * k + extra, full.height())
                },
            );
            let r = (RADIUS * k) as u8;
            let corners = if island {
                CornerRadius::same((body.width().min(body.height()) / 2.0) as u8)
            } else {
                // Square where it meets the screen's edge.
                match side {
                    0 => CornerRadius { nw: r, ne: r, sw: 0, se: 0 },
                    1 => CornerRadius { nw: 0, ne: r, sw: 0, se: r },
                    _ => CornerRadius { nw: r, ne: 0, sw: r, se: 0 },
                }
            };
            p.rect_filled(body, corners, pal.body);
            if !island {
                p.add(edge_shoulders(body, SHOULDER * k, pal.body, side));
            }
            p.rect_stroke(body, corners, Stroke::new(1.0, pal.rim), StrokeKind::Inside);

            // A part `a` along the bar from its start, `len` long, inset across it.
            let span = |a: f32, len: f32| {
                if vert {
                    Rect::from_min_size(
                        Pos2::new(body.left() + 4.0 * k, body.top() + a),
                        Vec2::new(body.width() - 8.0 * k, len),
                    )
                } else {
                    Rect::from_min_size(
                        Pos2::new(body.left() + a, body.top() + 4.0 * k),
                        Vec2::new(len, body.height() - 8.0 * k),
                    )
                }
            };
            // Slot 0 is Start; app i is slot i + 1, widened by its dock scale.
            let slot = |i: usize| {
                let from: f32 = SLOT + scales[..i.saturating_sub(1)].iter().sum::<f32>() * SLOT;
                let w = if i == 0 { 1.0 } else { scales[i - 1] };
                span((PAD + if i == 0 { 0.0 } else { from }) * k, SLOT * w * k)
            };
            // The running mark sits on the screen-edge side of an app; its icon leans away.
            let lean = match side {
                0 => Vec2::new(0.0, -2.0),
                1 => Vec2::new(2.0, 0.0),
                _ => Vec2::new(-2.0, 0.0),
            };
            let mark = |s: Rect, w: f32, k: f32| match side {
                0 => Rect::from_center_size(
                    Pos2::new(s.center().x, s.bottom() - 2.5 * k),
                    Vec2::new(w, 3.0 * k),
                ),
                1 => Rect::from_center_size(
                    Pos2::new(s.left() + 2.5 * k, s.center().y),
                    Vec2::new(3.0 * k, w),
                ),
                _ => Rect::from_center_size(
                    Pos2::new(s.right() - 2.5 * k, s.center().y),
                    Vec2::new(3.0 * k, w),
                ),
            };
            // Start.
            let s0 = slot(0);
            let rs = ui::hit(ui, s0, "bar-start");
            if rs.hovered() {
                p.rect_filled(s0, 10.0 * k, pal.tile_hover);
            }
            start_mark(&p, s0.center(), 20.0 * k, pal.accent);
            if rs.on_hover_text(crate::i18n::tr("Start")).clicked() {
                start = true;
            }
            // Apps.
            for (i, (app, _)) in apps.iter().enumerate() {
                let s = slot(i + 1);
                let r = ui::hit(ui, s, ("bar-app", &app.exe));
                if r.hovered() {
                    p.rect_filled(s, 10.0 * k, pal.tile_hover);
                }
                let icon =
                    Rect::from_center_size(s.center() + lean * k, Vec2::splat(24.0 * k * scales[i]));
                let exe = app.exe.clone();
                match self.images.get(&ctx, &format!("slot:{exe}"), || {
                    Source::Shell(exe.clone(), 64)
                }) {
                    Some(tex) => egui::Image::new((tex.id(), icon.size())).paint_at(ui, icon),
                    None => ui::letter_tile(&p, icon, &name_of(&app.exe), 6.0 * k),
                }
                if !app.windows.is_empty() {
                    let front = self.bar_front.is_some_and(|f| app.windows.contains(&f));
                    let w = if front { 14.0 } else { 5.0 } * k;
                    p.rect_filled(mark(s, w, k), 1.5 * k, if front { pal.accent } else { pal.dim });
                }
                // With previews on, resting on a running app shows its windows instead of a label.
                let r = if previews && !app.windows.is_empty() {
                    if r.hovered() {
                        hover_slot = Some((i, (s.center().to_vec2() * ppp).to_pos2()));
                    }
                    r
                } else {
                    r.on_hover_text(name_of(&app.exe))
                };
                if r.clicked() || r.secondary_clicked() {
                    clicked = Some((i, r.secondary_clicked()));
                    menu_at = (s.center().to_vec2() * ppp).to_pos2();
                }
            }
            let mut a = PAD * k + extra + (PAD + SLOT * (apps.len() + 1) as f32) * k;
            if let Some((title, artist, playing)) = &song {
                let r = span(a, (song_l - 6.0) * k);
                let hit = ui::hit(ui, r, "bar-song");
                if hit.hovered() {
                    p.rect_filled(r, 10.0 * k, pal.tile_hover);
                }
                let art = if vert {
                    Rect::from_center_size(r.center(), Vec2::splat(28.0 * k))
                } else {
                    Rect::from_min_size(
                        Pos2::new(r.left() + 6.0 * k, r.center().y - 14.0 * k),
                        Vec2::splat(28.0 * k),
                    )
                };
                match &self.art {
                    Some(t) => ui::image_fill(ui, t, art, 6.0 * k, Color32::WHITE),
                    None => {
                        p.rect_filled(art, 6.0 * k, pal.tile);
                        icons::at(&p, Icon::Music, art.center(), 14.0 * k, pal.dim);
                    }
                }
                if !vert {
                    let tx = art.right() + 8.0 * k;
                    let tw = r.right() - tx - 6.0 * k;
                    ui::text(
                        &p,
                        Pos2::new(tx, r.center().y - 7.0 * k),
                        Align2::LEFT_CENTER,
                        title,
                        theme::semibold(11.5 * k),
                        pal.text,
                        tw,
                    );
                    ui::text(
                        &p,
                        Pos2::new(tx, r.center().y + 8.0 * k),
                        Align2::LEFT_CENTER,
                        artist,
                        theme::sans(10.5 * k),
                        pal.dim,
                        tw,
                    );
                }
                if !playing {
                    icons::at(&p, Icon::Pause, art.center(), 12.0 * k, Color32::WHITE);
                }
                let tip = if vert {
                    format!("{title}\n{artist}")
                } else {
                    crate::i18n::tr(if *playing { "Pause" } else { "Play" }).to_string()
                };
                song_click = hit.on_hover_text(tip).clicked();
                a += song_l * k;
            }
            if let Some((left, running)) = timer {
                let r = span(a, (timer_l - 6.0) * k);
                let hit = ui::hit(ui, r, "bar-timer");
                if hit.hovered() {
                    p.rect_filled(r, 10.0 * k, pal.tile_hover);
                }
                let col = if running { pal.accent } else { pal.dim };
                let (icon_at, text_at, align) = if vert {
                    (
                        r.center() - Vec2::new(0.0, 9.0 * k),
                        r.center() + Vec2::new(0.0, 9.0 * k),
                        Align2::CENTER_CENTER,
                    )
                } else {
                    (
                        Pos2::new(r.left() + 14.0 * k, r.center().y),
                        Pos2::new(r.left() + 26.0 * k, r.center().y),
                        Align2::LEFT_CENTER,
                    )
                };
                icons::at(&p, Icon::Timer, icon_at, 14.0 * k, col);
                p.text(
                    text_at,
                    align,
                    format!("{}:{:02}", left / 60, left % 60),
                    theme::mono(if vert { 10.0 } else { 11.5 } * k),
                    col,
                );
                timer_click = hit.clicked();
                a += timer_l * k;
            }
            if tray_l > 0.0 {
                let n = tray_on.len() + usize::from(!tray_off.is_empty());
                for i in 0..n {
                    let r = span(a + TRAY_SLOT * i as f32 * k, TRAY_SLOT * k);
                    let hit = ui::hit(ui, r, ("bar-tray", i));
                    if hit.hovered() {
                        p.rect_filled(r.shrink(2.0 * k), 6.0 * k, pal.tile_hover);
                    }
                    let c = r.center();
                    let Some(t) = tray_on.get(i) else {
                        // The arrow: the icons Windows keeps behind it.
                        let d = 4.0 * k;
                        let (tip, a1, a2) = match side {
                            0 => (c - Vec2::new(0.0, d / 2.0), Vec2::new(-d, d), Vec2::new(d, d)),
                            1 => (c + Vec2::new(d / 2.0, 0.0), Vec2::new(-d, -d), Vec2::new(-d, d)),
                            _ => (c - Vec2::new(d / 2.0, 0.0), Vec2::new(d, -d), Vec2::new(d, d)),
                        };
                        let st = Stroke::new(1.6 * k, pal.text);
                        p.line_segment([tip + a1, tip], st);
                        p.line_segment([tip, tip + a2], st);
                        if hit.on_hover_text(crate::i18n::tr("Show hidden icons")).clicked() {
                            arrow_click = Some(c);
                        }
                        continue;
                    };
                    let icon = Rect::from_center_size(c, Vec2::splat(16.0 * k));
                    match self.images.peek(&tray_key(t)) {
                        Some(tex) => egui::Image::new((tex.id(), icon.size())).paint_at(ui, icon),
                        None => {
                            p.circle_filled(c, 3.0 * k, pal.dim);
                        }
                    }
                    let hit = if t.tip.is_empty() { hit } else { hit.on_hover_text(&t.tip) };
                    if hit.clicked() || hit.secondary_clicked() {
                        tray_click = Some((i, hit.secondary_clicked(), c));
                    }
                }
                a += tray_l * k;
            }
            {
                let r = span(a, (qs_l - 6.0) * k);
                let hit = ui::hit(ui, r, "bar-qs");
                if hit.hovered() {
                    p.rect_filled(r, 10.0 * k, pal.tile_hover);
                }
                // Wi-Fi, volume, battery: in a row along the bottom, stacked down a side.
                let at = |i: f32| {
                    if vert {
                        Pos2::new(r.center().x, r.top() + (12.0 + 18.0 * i) * k)
                    } else {
                        Pos2::new(r.left() + (15.0 + 22.0 * i) * k, r.center().y)
                    }
                };
                let off = if wifi == Some(false) {
                    pal.dim
                } else {
                    pal.text
                };
                icons::at(&p, Icon::Wifi, at(0.0), 14.0 * k, off);
                let vol = if sound { Icon::Volume } else { Icon::VolumeOff };
                icons::at(&p, vol, at(1.0), 14.0 * k, pal.text);
                if let Some((pct, charging)) = bat {
                    let col = if charging {
                        theme::kind::GREEN
                    } else if pct <= 20 {
                        theme::kind::RED
                    } else {
                        pal.text
                    };
                    let (pos, align) = if vert {
                        (at(2.0), Align2::CENTER_CENTER)
                    } else {
                        (Pos2::new(r.left() + 52.0 * k, r.center().y), Align2::LEFT_CENTER)
                    };
                    p.text(
                        pos,
                        align,
                        format!("{pct}%"),
                        theme::semibold(if vert { 10.0 } else { 11.0 } * k),
                        col,
                    );
                }
                qs_click = hit
                    .on_hover_text(crate::i18n::tr("Quick settings"))
                    .clicked();
            }
            // The clock: time and date along the bottom; time and day down a side.
            let now = sys::local_time();
            let c = if vert {
                Pos2::new(body.center().x, body.bottom() - (PAD + clock_l / 2.0) * k)
            } else {
                Pos2::new(body.right() - (PAD + CLOCK_W / 2.0) * k, body.center().y)
            };
            ui::text(
                &p,
                c - Vec2::new(0.0, 8.0 * k),
                Align2::CENTER_CENTER,
                &sys::clock_text(now.wHour, now.wMinute),
                theme::semibold(if vert { 11.0 } else { 12.5 } * k),
                pal.text,
                if vert { body.width() - 4.0 * k } else { CLOCK_W * k },
            );
            const MONTHS: [&str; 12] = [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ];
            let month = crate::i18n::tr(MONTHS[(now.wMonth as usize).clamp(1, 12) - 1]);
            p.text(
                c + Vec2::new(0.0, 9.0 * k),
                Align2::CENTER_CENTER,
                if vert {
                    now.wDay.to_string()
                } else {
                    format!("{} {}", now.wDay, month)
                },
                theme::sans(11.0 * k),
                pal.dim,
            );
        });

        if start {
            if self.store.settings.brim_start {
                self.toggle_start(ctx);
            } else {
                taskbar::open_start();
            }
        }
        if song_click {
            let _ = self.media_tx.send(crate::MediaCmd::Toggle);
        }
        if timer_click {
            self.toggle_focus();
        }
        if qs_click {
            sys::open("ms-actioncenter:controlcenter/&showFooter=true");
        }
        let place = self.bar_screens[si].placed;
        if let Some(k) = place {
            let ppp = ctx.pixels_per_point();
            let to_screen = |c: Pos2| Pos2::new(k[0] as f32 + c.x * ppp, k[1] as f32 + c.y * ppp);
            if si == 0 {
                crate::notify_area::follow(k);
            }
            if let Some((i, right, c)) = tray_click {
                let at = to_screen(c);
                crate::notify_area::click(&tray_on[i], right, (at.x as i32, at.y as i32));
            }
            if let Some(c) = arrow_click {
                let just_closed = self
                    .bar_tray_closed
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
                self.bar_tray_open = if self.bar_tray_open.is_some() || just_closed {
                    None
                } else {
                    self.bar_tray_placed = false;
                    Some(inner_edge(k, (c.to_vec2() * ppp).to_pos2(), side))
                };
            }
        }
        if let Some((i, right)) = clicked {
            let (app, pinned) = &apps[i];
            if right {
                if let Some(k) = place {
                    self.bar_menu = Some(BarMenu {
                        app: app.clone(),
                        pinned: *pinned,
                        x: inner_edge(k, menu_at, side).x,
                        y: inner_edge(k, menu_at, side).y,
                    });
                    self.bar_menu_placed = false;
                    self.bar_preview = None;
                }
            } else if previews && app.windows.len() > 1 {
                // Several windows: show them to choose from (a second click closes them).
                let just_closed = self
                    .bar_preview_closed
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
                if !just_closed && let Some(k) = place {
                    let a = inner_edge(k, menu_at, side);
                    self.open_preview(ctx, app, a.x, a.y, true);
                }
            } else {
                self.bar_preview = None;
                if app.windows.is_empty() && si > 0 {
                    // Started from this screen's bar: its window opens here.
                    self.bar_launch = Some((app.exe.clone(), scr, Instant::now()));
                }
                self.bar_open(app);
            }
        }
        let k = place?;
        hover_slot.map(|(i, c)| {
            let a = inner_edge(k, c, side);
            (apps[i].0.clone(), a.x, a.y)
        })
    }

    /// Resting on an app opens its previews; moving to another app while they're
    /// up (opened by resting) switches at once. Then the previews and the menu.
    fn bar_hover_ui(&mut self, ctx: &egui::Context, over: Option<(BarApp, f32, f32)>) {
        match &over {
            Some((app, x, y)) => {
                if !self
                    .bar_hover
                    .as_ref()
                    .is_some_and(|h| h.0.eq_ignore_ascii_case(&app.exe))
                {
                    self.bar_hover = Some((app.exe.clone(), Instant::now()));
                }
                let since = self.bar_hover.as_ref().map_or(Duration::ZERO, |h| h.1.elapsed());
                let showing = self
                    .bar_preview
                    .as_ref()
                    .is_some_and(|p| p.exe.eq_ignore_ascii_case(&app.exe));
                let hover_up = self.bar_preview.as_ref().is_some_and(|p| !p.clicked);
                if !showing && self.bar_menu.is_none() {
                    if since >= crate::bar_preview::HOVER || hover_up {
                        self.open_preview(ctx, app, *x, *y, false);
                    } else {
                        ctx.request_repaint_after(crate::bar_preview::HOVER.saturating_sub(since));
                    }
                }
            }
            None => self.bar_hover = None,
        }
        let over_slot = over.is_some_and(|(a, _, _)| {
            self.bar_preview
                .as_ref()
                .is_some_and(|p| p.exe.eq_ignore_ascii_case(&a.exe))
        });
        self.preview_ui(ctx, over_slot);
        self.bar_menu_ui(ctx);
    }

    /// The icons behind the tray's arrow, in a small grid beside it.
    fn tray_flyout_ui(&mut self, ctx: &egui::Context) {
        let Some(at) = self.bar_tray_open else { return };
        let all = self.store.settings.bar_tray_all;
        let icons: Vec<crate::notify_area::TrayIcon> = crate::notify_area::ICONS
            .lock()
            .unwrap()
            .iter()
            .filter(|i| !i.hidden && !all && !self.bar_tray_shown.contains(&i.hwnd))
            .cloned()
            .collect();
        const CELL: f32 = 36.0;
        let cols = icons.len().clamp(1, 5);
        let rows = icons.len().div_ceil(cols).max(1);
        let k = 1.0 / ctx.zoom_factor();
        let size = Vec2::new(8.0 + CELL * cols as f32, 8.0 + CELL * rows as f32) * k;
        let ppp = ctx.pixels_per_point();
        let (w, h) = (size.x * ppp, size.y * ppp);
        let side = self.store.settings.bar_position.min(2);
        let Pos2 { x, y } = beside(at, w, h, 8.0 * k * ppp, side, screen_at(at));
        let outside = sys::cursor_pos().is_some_and(|(cx, cy)| {
            let (cx, cy) = (cx as f32, cy as f32);
            cx < x || cx > x + w || cy < y || cy > y + h
        });
        if sys::mouse_down() && outside {
            self.bar_tray_open = None;
            self.bar_tray_closed = Some(Instant::now());
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        let pal = self.pal();
        let builder = ViewportBuilder::default()
            .with_title(TRAY_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size);
        let mut pick = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("brim-bar-tray"), builder, |ui, _| {
            let ctx = ui.ctx().clone();
            if !self.bar_tray_placed {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y) / ppp));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                if let Some(hw) = sys::own_window_titled(TRAY_TITLE) {
                    sys::plain_window(hw);
                    no_activate(hw);
                    self.bar_tray_placed = true;
                }
            }
            let p = ui.painter().clone();
            let full = ui.max_rect();
            p.rect_filled(full, 12.0 * k, pal.body);
            p.rect_stroke(full, 12.0 * k, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
            for (i, t) in icons.iter().enumerate() {
                let r = Rect::from_min_size(
                    full.min
                        + Vec2::new(4.0 + CELL * (i % cols) as f32, 4.0 + CELL * (i / cols) as f32)
                            * k,
                    Vec2::splat(CELL * k),
                );
                let hit = ui::hit(ui, r, ("bar-tray-more", i));
                if hit.hovered() {
                    p.rect_filled(r.shrink(2.0 * k), 8.0 * k, pal.tile_hover);
                }
                let icon = Rect::from_center_size(r.center(), Vec2::splat(18.0 * k));
                match self.images.peek(&tray_key(t)) {
                    Some(tex) => egui::Image::new((tex.id(), icon.size())).paint_at(ui, icon),
                    None => {
                        p.circle_filled(r.center(), 3.0 * k, pal.dim);
                    }
                }
                let hit = if t.tip.is_empty() { hit } else { hit.on_hover_text(&t.tip) };
                if hit.clicked() || hit.secondary_clicked() {
                    let c = (r.center().to_vec2() * ppp).to_pos2();
                    pick = Some((i, hit.secondary_clicked(), Pos2::new(x + c.x, y + c.y)));
                }
            }
        });
        if let Some((i, right, at)) = pick {
            crate::notify_area::click(&icons[i], right, (at.x as i32, at.y as i32));
            self.bar_tray_open = None;
        }
    }

    /// The right-click menu: the app's name (opens another window), pin or unpin,
    /// and close its windows. A click anywhere else closes it.
    fn bar_menu_ui(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.bar_menu.clone() else {
            return;
        };
        let tr = crate::i18n::tr;
        let mut items = vec![
            (name_of(&menu.app.exe), 0u8),
            (
                tr(if menu.pinned {
                    "Unpin from taskbar"
                } else {
                    "Pin to taskbar"
                })
                .to_string(),
                1,
            ),
        ];
        match menu.app.windows.len() {
            0 => {}
            1 => items.push((tr("Close window").to_string(), 2)),
            _ => items.push((tr("Close all windows").to_string(), 2)),
        }
        const W: f32 = 220.0;
        const ROW: f32 = 34.0;
        let k = 1.0 / ctx.zoom_factor();
        let size = Vec2::new(W, 12.0 + ROW * items.len() as f32) * k;
        let ppp = ctx.pixels_per_point();
        let (w, h) = (size.x * ppp, size.y * ppp);
        let at = Pos2::new(menu.x, menu.y);
        let side = self.store.settings.bar_position.min(2);
        let Pos2 { x, y } = beside(at, w, h, 8.0 * k * ppp, side, screen_at(at));
        let outside = sys::cursor_pos().is_some_and(|(cx, cy)| {
            let (cx, cy) = (cx as f32, cy as f32);
            cx < x || cx > x + w || cy < y || cy > y + h
        });
        if sys::mouse_down() && outside {
            self.bar_menu = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50)); // to see a click elsewhere
        let pal = self.pal();
        let builder = ViewportBuilder::default()
            .with_title(MENU_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size);
        let mut pick = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("brim-bar-menu"), builder, |ui, _| {
            let ctx = ui.ctx().clone();
            if !self.bar_menu_placed {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y) / ppp));
                if let Some(hw) = sys::own_window_titled(MENU_TITLE) {
                    sys::plain_window(hw);
                    no_activate(hw);
                    self.bar_menu_placed = true;
                }
            }
            let p = ui.painter().clone();
            let full = ui.max_rect();
            p.rect_filled(full, 12.0 * k, pal.body);
            p.rect_stroke(full, 12.0 * k, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
            for (i, (label, what)) in items.iter().enumerate() {
                let r = Rect::from_min_size(
                    full.min + Vec2::new(6.0, 6.0 + ROW * i as f32) * k,
                    Vec2::new(W - 12.0, ROW) * k,
                );
                let hit = ui::hit(ui, r, ("bar-menu", i));
                if hit.hovered() {
                    p.rect_filled(r, 8.0 * k, pal.tile_hover);
                }
                let ic = Pos2::new(r.left() + 18.0 * k, r.center().y);
                match what {
                    0 => {
                        let exe = menu.app.exe.clone();
                        let rect = Rect::from_center_size(ic, Vec2::splat(18.0 * k));
                        match self.images.get(&ctx, &format!("slot:{exe}"), || {
                            Source::Shell(exe.clone(), 64)
                        }) {
                            Some(tex) => egui::Image::new((tex.id(), rect.size())).paint_at(ui, rect),
                            None => ui::letter_tile(&p, rect, label, 4.0 * k),
                        }
                    }
                    1 => icons::at(&p, Icon::Pin, ic, 14.0 * k, pal.dim),
                    _ => icons::at(&p, Icon::X, ic, 14.0 * k, pal.dim),
                }
                ui::text(
                    &p,
                    Pos2::new(r.left() + 36.0 * k, r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    if *what == 0 { theme::semibold(12.5 * k) } else { theme::sans(12.5 * k) },
                    pal.text,
                    r.width() - 44.0 * k,
                );
                if hit.clicked() {
                    pick = Some(*what);
                }
            }
        });
        let Some(what) = pick else { return };
        match what {
            0 => sys::open(&menu.app.exe),
            1 => {
                let pins = &mut self.store.settings.bar_pins;
                if menu.pinned {
                    pins.retain(|p| !p.eq_ignore_ascii_case(&menu.app.exe));
                } else {
                    pins.push(menu.app.exe.clone());
                }
                self.store.save();
            }
            _ => {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                for w in &menu.app.windows {
                    let _ = unsafe {
                        PostMessageW(Some(HWND(*w as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0))
                    };
                }
            }
        }
        self.bar_menu = None;
    }

    /// Win+1 to Win+9, and Win+0 for the tenth: the app at that place on the bar.
    pub(crate) fn bar_key(&mut self, n: usize) {
        if !self.store.settings.brim_taskbar {
            return;
        }
        if let Some((app, _)) = shown(&self.store.settings.bar_pins, &self.bar_apps).get(n) {
            self.bar_open(app);
        }
    }

    /// A click on an app: start it, bring it forward, or, in front already, its
    /// next window or tuck it away if it has one.
    fn bar_open(&mut self, app: &BarApp) {
        if app.windows.is_empty() {
            sys::open(&app.exe);
            return;
        }
        match self
            .bar_front
            .and_then(|f| app.windows.iter().position(|w| *w == f))
        {
            Some(at) if app.windows.len() > 1 => {
                crate::alttab::activate(app.windows[(at + 1) % app.windows.len()])
            }
            Some(at) => unsafe {
                let _ = ShowWindow(HWND(app.windows[at] as *mut _), SW_MINIMIZE);
                self.bar_front = None;
            },
            None => crate::alttab::activate(app.windows[0]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(exe: &str) -> BarApp {
        BarApp {
            exe: exe.into(),
            windows: vec![1],
        }
    }

    #[test]
    fn popups_open_beside_the_bar_and_stay_on_screen() {
        let m = [0, 0, 1920, 1080];
        // Bottom: above, centred, pushed in from the screen's edge.
        assert_eq!(beside(Pos2::new(960.0, 1030.0), 200.0, 100.0, 8.0, 0, m), Pos2::new(860.0, 922.0));
        assert_eq!(beside(Pos2::new(20.0, 1030.0), 200.0, 100.0, 8.0, 0, m).x, 8.0);
        // Left: to its right; right: to its left; both centred on the point.
        assert_eq!(beside(Pos2::new(48.0, 500.0), 200.0, 100.0, 8.0, 1, m), Pos2::new(56.0, 450.0));
        assert_eq!(beside(Pos2::new(1872.0, 1060.0), 200.0, 100.0, 8.0, 2, m), Pos2::new(1664.0, 972.0));
    }

    #[test]
    fn windows_count_on_the_screen_holding_their_centre() {
        let screens = [[0, 0, 1920, 1080], [-1280, 0, 0, 1024]];
        assert_eq!(screen_of(Some((960, 500)), &screens), 0);
        assert_eq!(screen_of(Some((-10, 500)), &screens), 1);
        // Minimized windows sit far off every screen: the main screen's.
        assert_eq!(screen_of(Some((-32000, -32000)), &screens), 0);
        assert_eq!(screen_of(None, &screens), 0);
    }

    #[test]
    fn dock_growth_is_full_under_the_pointer_and_fits_its_room() {
        assert_eq!(dock_falloff(0.0), 1.0);
        assert_eq!(dock_falloff(DOCK_REACH), 0.0);
        // Pointer anywhere along a row of slots: the extra width stays within the room kept.
        for at in 0..=40 {
            let x = at as f32 / 10.0;
            let extra: f32 = (0..12).map(|i| dock_falloff((x - (i as f32 + 0.5)).abs())).sum();
            assert!(extra <= DOCK_REACH + 0.5, "{x}: {extra}");
        }
    }

    #[test]
    fn running_apps_keep_their_order_and_pins_come_first() {
        let old = vec![app("b.exe"), app("a.exe")];
        let m = merge(&old, vec![app("A.EXE"), app("c.exe"), app("b.exe")]);
        let names: Vec<&str> = m.iter().map(|a| a.exe.as_str()).collect();
        assert_eq!(names, ["b.exe", "A.EXE", "c.exe"]);
        let s = shown(&["c.exe".into(), "z.exe".into()], &m);
        let names: Vec<(&str, bool)> = s.iter().map(|(a, p)| (a.exe.as_str(), *p)).collect();
        assert_eq!(
            names,
            [
                ("c.exe", true),
                ("z.exe", true),
                ("b.exe", false),
                ("A.EXE", false)
            ]
        );
        assert!(s[1].0.windows.is_empty());
        assert_eq!(name_of(r"C:\x\chrome.exe"), "Chrome");
    }
}
