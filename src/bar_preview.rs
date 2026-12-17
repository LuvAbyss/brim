//! Window previews on Brim's taskbar: resting the pointer on an app shows each
//! of its windows, live, with its title. Click one to bring it forward, or its X
//! to close it. Clicking an app with several windows shows them too.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions,
    Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use crate::bar::{BarApp, name_of, no_activate};
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::{Brim, sys, theme, ui};

const TITLE: &str = "Brim previews";
/// A preview card at 100%: its picture area and the title row above it.
const CARD_W: f32 = 200.0;
const PIC_H: f32 = 116.0;
const TITLE_H: f32 = 28.0;
const PAD: f32 = 8.0;
/// Resting this long on an app opens its previews.
pub const HOVER: Duration = Duration::from_millis(400);

pub(crate) struct Preview {
    pub exe: String,
    wins: Vec<(isize, String)>,
    /// The app's slot centre and the bar's top, in screen pixels.
    x: f32,
    y: f32,
    /// Opened by a click: stays until a click elsewhere, not just until the pointer leaves.
    pub clicked: bool,
    away: Option<Instant>,
    placed: bool,
    pics: HashMap<isize, TextureHandle>,
    rx: Receiver<(isize, ColorImage)>,
    shot: Instant,
}

/// Take pictures of these windows on a worker thread.
fn snap(wins: &[(isize, String)], ctx: &egui::Context) -> Receiver<(isize, ColorImage)> {
    let (tx, rx) = channel();
    let hs: Vec<isize> = wins.iter().map(|w| w.0).collect();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for h in hs {
            if let Some(img) = crate::alttab::picture(h)
                && tx.send((h, img)).is_err()
            {
                return;
            }
            ctx.request_repaint();
        }
    });
    rx
}

impl Brim {
    /// Show `app`'s windows above its slot (`x` its centre, `y` the bar's top, in pixels).
    pub(crate) fn open_preview(&mut self, ctx: &egui::Context, app: &BarApp, x: f32, y: f32, clicked: bool) {
        let titles = crate::alttab::windows_now();
        let wins: Vec<(isize, String)> = app
            .windows
            .iter()
            .map(|h| {
                let t = titles.iter().find(|w| w.0 == *h).map(|w| w.1.clone());
                (*h, t.unwrap_or_else(|| name_of(&app.exe)))
            })
            .collect();
        if wins.is_empty() {
            return;
        }
        let rx = snap(&wins, ctx);
        self.bar_preview = Some(Preview {
            exe: app.exe.clone(),
            wins,
            x,
            y,
            clicked,
            away: None,
            placed: false,
            pics: HashMap::new(),
            rx,
            shot: Instant::now(),
        });
    }

    /// The previews while they're up; `over_slot` is whether the pointer is on their app.
    pub(crate) fn preview_ui(&mut self, ctx: &egui::Context, over_slot: bool) {
        let Some(mut pv) = self.bar_preview.take() else {
            return;
        };
        for (h, img) in pv.rx.try_iter() {
            pv.pics.insert(h, ctx.load_texture(format!("preview-{h}"), img, TextureOptions::LINEAR));
        }
        // Live: new pictures every second.
        if pv.shot.elapsed() > Duration::from_secs(1) {
            pv.rx = snap(&pv.wins, ctx);
            pv.shot = Instant::now();
        }
        let k = 1.0 / ctx.zoom_factor();
        let ppp = ctx.pixels_per_point();
        let n = pv.wins.len() as f32;
        // Narrower cards when there are many, so they fit on the screen.
        // The screen whose bar they hang from.
        let at = egui::Pos2::new(pv.x, pv.y);
        let on = crate::bar::screen_at(at);
        let screen = (on[2] - on[0]) as f32;
        let fit = ((screen / ppp / k - 40.0 - PAD) / n - PAD).min(CARD_W).max(80.0);
        let scale = fit / CARD_W;
        let size = Vec2::new(PAD + n * (fit + PAD), PAD * 2.0 + TITLE_H + PIC_H * scale) * k;
        let (w, h) = (size.x * ppp, size.y * ppp);
        let gap = 8.0 * k * ppp;
        let side = self.store.settings.bar_position.min(2);
        let egui::Pos2 { x, y } = crate::bar::beside(at, w, h, gap, side, on);
        // The cards and the gap between them and the bar.
        let inside = sys::cursor_pos().is_some_and(|(cx, cy)| {
            let (cx, cy) = (cx as f32, cy as f32);
            cx >= x - gap && cx <= x + w + gap && cy >= y - gap && cy <= y + h + gap
        });
        if pv.clicked {
            if sys::mouse_down() && !inside && !over_slot {
                self.bar_preview_closed = Some(Instant::now());
                return;
            }
        } else if inside || over_slot {
            pv.away = None;
        } else if pv.away.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(300) {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        let pal = self.pal();
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size);
        let mut pick: Option<isize> = None;
        let mut shut: Option<isize> = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("brim-previews"), builder, |ui, _| {
            let ctx = ui.ctx().clone();
            if !pv.placed {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y) / ppp));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                if let Some(hw) = sys::own_window_titled(TITLE) {
                    sys::plain_window(hw);
                    no_activate(hw);
                    pv.placed = true;
                }
            }
            let p = ui.painter().clone();
            let full = ui.max_rect();
            p.rect_filled(full, 14.0 * k, pal.body);
            p.rect_stroke(full, 14.0 * k, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
            for (i, (hwnd, title)) in pv.wins.iter().enumerate() {
                let card = Rect::from_min_size(
                    full.min + Vec2::new(PAD + i as f32 * (fit + PAD), PAD) * k,
                    Vec2::new(fit, TITLE_H + PIC_H * scale) * k,
                );
                let hit = ui::hit(ui, card, ("preview", hwnd));
                if hit.hovered() {
                    p.rect_filled(card, 10.0 * k, pal.tile_hover);
                }
                // Title, and the X while the card is under the pointer.
                let xr = Rect::from_center_size(
                    Pos2::new(card.right() - 14.0 * k, card.top() + TITLE_H / 2.0 * k),
                    Vec2::splat(20.0 * k),
                );
                let tw = card.width() - if hit.hovered() { 40.0 } else { 16.0 } * k;
                ui::text(
                    &p,
                    Pos2::new(card.left() + 8.0 * k, card.top() + TITLE_H / 2.0 * k),
                    Align2::LEFT_CENTER,
                    title,
                    theme::medium(11.5 * k),
                    pal.text,
                    tw,
                );
                let close = ui::hit(ui, xr, ("preview-x", hwnd));
                if hit.hovered() || close.hovered() {
                    if close.hovered() {
                        p.rect_filled(xr, 6.0 * k, crate::theme::kind::RED);
                    }
                    icons::at(&p, Icon::X, xr.center(), 11.0 * k, pal.text);
                }
                let area = Rect::from_min_max(
                    Pos2::new(card.left() + 6.0 * k, card.top() + TITLE_H * k),
                    card.right_bottom() - Vec2::splat(6.0 * k),
                );
                match pv.pics.get(hwnd) {
                    Some(tex) => {
                        let s = tex.resolution_vec2();
                        let fit = (area.width() / s.x).min(area.height() / s.y);
                        let r = Rect::from_center_size(area.center(), s * fit);
                        ui::image_fill(ui, tex, r, 6.0 * k, egui::Color32::WHITE);
                    }
                    None => {
                        // Minimized, or not taken yet: the app's icon.
                        let r = Rect::from_center_size(area.center(), Vec2::splat(32.0 * k));
                        let exe = pv.exe.clone();
                        match self.images.get(&ctx, &format!("slot:{exe}"), || {
                            Source::Shell(exe.clone(), 64)
                        }) {
                            Some(t) => egui::Image::new((t.id(), r.size())).paint_at(ui, r),
                            None => ui::letter_tile(&p, r, title, 8.0 * k),
                        }
                    }
                }
                if close.clicked() {
                    shut = Some(*hwnd);
                } else if hit.clicked() {
                    pick = Some(*hwnd);
                }
            }
        });
        if let Some(h) = shut {
            let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            pv.wins.retain(|w| w.0 != h);
            pv.placed = false; // one card fewer: resize
            if pv.wins.is_empty() {
                return;
            }
        }
        if let Some(h) = pick {
            crate::alttab::activate(h);
            return;
        }
        self.bar_preview = Some(pv);
    }
}
