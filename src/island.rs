//! The island itself: where it sits, how it moves between its resting shapes
//! and the open card, what the resting pill shows, and the card's frame and
//! tab row. Measurements follow `F:\Shalom\rea-notes.md` §2–3.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2};

use crate::icons::{self, Icon};
use crate::store::{OpenOn, Position, Tab, Visualizer};
use crate::theme::{self, CARD_RADIUS, CARD_W, PILL, Palette, SLIM_SIDE, SLIM_TOP, fade, mix};
use crate::ui;
use crate::{Brim, FocusPhase, Hud, sys};

/// The transparent window the island is drawn in (points).
pub const WIN: Vec2 = Vec2::new(440.0, 260.0);

/// A camera preview or a QR code makes the card this tall.
pub const TALL: f32 = 232.0;

/// What the island shows while the card is closed.
#[derive(Clone, PartialEq, Debug)]
pub enum Rest {
    Slim,
    Music,
    Recording,
    Timer,
    Pop,
    Hud(Hud),
}

/// The island's rectangle, sprung towards its target so it grows and
/// shrinks smoothly (with a touch of bounce unless motion is reduced).
#[derive(Default)]
pub struct Anim {
    cur: [f32; 4],
    vel: [f32; 4],
    started: bool,
}

impl Anim {
    fn step(&mut self, target: Rect, dt: f32, reduce: bool) -> Rect {
        let t = [target.left(), target.top(), target.width(), target.height()];
        if !self.started {
            self.cur = t;
            self.started = true;
        }
        let (omega, zeta) = if reduce { (20.0f32, 1.0f32) } else { (15.0, 0.74) };
        let steps = ((dt / 0.004).ceil() as usize).clamp(1, 20);
        let h = dt / steps as f32;
        for _ in 0..steps {
            for i in 0..4 {
                let a = omega * omega * (t[i] - self.cur[i]) - 2.0 * zeta * omega * self.vel[i];
                self.vel[i] += a * h;
                self.cur[i] += self.vel[i] * h;
            }
        }
        if (0..4).all(|i| (t[i] - self.cur[i]).abs() < 0.3 && self.vel[i].abs() < 2.0) {
            self.cur = t;
            self.vel = [0.0; 4];
        }
        Rect::from_min_size(Pos2::new(self.cur[0], self.cur[1]), Vec2::new(self.cur[2].max(1.0), self.cur[3].max(1.0)))
    }

    fn settled(&self) -> bool {
        self.vel.iter().all(|v| *v == 0.0)
    }
}

impl Brim {
    // ---------- opening and closing ----------

    pub(crate) fn toggle_card(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open_card();
            self.opened_by_key = true;
        }
    }

    pub(crate) fn open_card(&mut self) {
        let s = &self.store.settings;
        let playing = self.media.lock().unwrap().available;
        let mut tab = match s.open_on {
            OpenOn::Music if playing => Tab::Music,
            OpenOn::Music => Tab::Widgets,
            OpenOn::Last => s.last_tab,
        };
        if self.pop.is_some() {
            tab = Tab::Notifications;
        }
        if !s.panel_on(tab) {
            tab = s.panels.first().copied().unwrap_or(Tab::Music);
        }
        self.tab = tab;
        self.open = true;
        self.pop = None;
        self.hud = None;
        self.left_at = None;
        self.opened_by_key = false;
    }

    pub(crate) fn close(&mut self) {
        if self.open {
            self.store.settings.last_tab = self.tab;
            self.store.save();
        }
        self.open = false;
        self.hover_since = None;
        self.opened_by_key = false;
        self.camera = None;
        self.mic_test_until = None;
        self.share_error = None;
    }

    /// Open after the pointer rests on the island; close soon after it leaves.
    pub(crate) fn update_open(&mut self, ctx: &egui::Context) {
        if self.store.settings.hidden {
            if self.open {
                self.close();
            }
            return;
        }
        let inside = self.watch.inside.load(Ordering::Relaxed);
        let files_over = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !self.open {
            if files_over {
                self.open_card();
                self.tab = Tab::Files;
            } else if inside {
                let since = *self.hover_since.get_or_insert_with(Instant::now);
                let delay = Duration::from_millis(self.store.settings.hover_delay_ms as u64);
                if since.elapsed() >= delay {
                    self.open_card();
                } else {
                    ctx.request_repaint_after(delay - since.elapsed());
                }
            } else {
                self.hover_since = None;
            }
            return;
        }
        if inside {
            self.opened_by_key = false;
        }
        if files_over && self.tab != Tab::Files {
            self.tab = Tab::Files;
        }
        let busy = ctx.dragged_id().is_some() || ctx.egui_is_using_pointer();
        if inside || files_over || busy || self.opened_by_key {
            self.left_at = None;
        } else {
            let left = *self.left_at.get_or_insert_with(Instant::now);
            if left.elapsed() > Duration::from_millis(120) {
                self.close();
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    // ---------- where things go ----------

    fn rest(&self) -> Rest {
        if let Some((h, _)) = &self.hud {
            return Rest::Hud(h.clone());
        }
        if self.pop.is_some() {
            return Rest::Pop;
        }
        if self.recording.is_some() {
            return Rest::Recording;
        }
        let covered = self.store.settings.slim_when_covered && self.watch.covered.load(Ordering::Relaxed);
        if covered {
            return Rest::Slim;
        }
        let m = self.media.lock().unwrap();
        let recent = m.playing || self.paused_since.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        if m.available && recent {
            return Rest::Music;
        }
        drop(m);
        if self.focus.phase != FocusPhase::Idle {
            return Rest::Timer;
        }
        Rest::Slim
    }

    fn rest_rect(&self, rest: &Rest) -> Rect {
        let s = &self.store.settings;
        let gap = s.edge_gap;
        let size = |w: f32, h: f32| Vec2::new(w, h);
        match s.position {
            Position::Top => {
                let cx = WIN.x / 2.0;
                let (sz, top) = match rest {
                    Rest::Slim => (size(SLIM_TOP.0, SLIM_TOP.1), 0.0),
                    Rest::Pop => (size(340.0, 56.0), gap),
                    _ => (size(PILL.0, PILL.1), gap),
                };
                Rect::from_min_size(Pos2::new(cx - sz.x / 2.0, top), sz)
            }
            Position::Right => {
                let cy = WIN.y / 2.0;
                let (sz, right) = match rest {
                    Rest::Slim => (size(SLIM_SIDE.0, SLIM_SIDE.1), WIN.x),
                    Rest::Pop => (size(340.0, 56.0), WIN.x - gap),
                    Rest::Hud(_) => (size(PILL.0, PILL.1), WIN.x - gap),
                    _ => (size(PILL.1, 96.0), WIN.x - gap),
                };
                Rect::from_min_size(Pos2::new(right - sz.x, cy - sz.y / 2.0), sz)
            }
        }
    }

    pub(crate) fn card_height(&self) -> f32 {
        let tall = (self.tab == Tab::Call && self.camera.is_some()) || (self.tab == Tab::Files && (self.share.is_some() || self.share_error.is_some()));
        if tall { TALL } else { self.tab.height() }
    }

    fn card_rect(&self, h: f32) -> Rect {
        let s = &self.store.settings;
        match s.position {
            Position::Top => Rect::from_min_size(Pos2::new((WIN.x - CARD_W) / 2.0, s.edge_gap), Vec2::new(CARD_W, h)),
            Position::Right => Rect::from_min_size(Pos2::new(WIN.x - s.edge_gap - CARD_W, (WIN.y - h) / 2.0), Vec2::new(CARD_W, h)),
        }
    }

    /// Where hovering counts, around a resting island (window coordinates).
    fn hover_zone(&self, rest: &Rest, rect: Rect) -> Rect {
        if self.open {
            return rect.expand(6.0).union(Rect::from_min_max(Pos2::new(rect.left(), 0.0), rect.right_top()));
        }
        let base = match (self.store.settings.position, rest) {
            (Position::Top, Rest::Slim) => Rect::from_center_size(Pos2::new(WIN.x / 2.0, 9.0), Vec2::new(232.0, 18.0)),
            (Position::Right, Rest::Slim) => Rect::from_center_size(Pos2::new(WIN.x - 23.0, WIN.y / 2.0), Vec2::new(46.0, 164.0)),
            _ => rect.expand(4.0),
        };
        match self.store.settings.position {
            // Reach up to the screen edge so flicking the pointer up finds it.
            Position::Top => base.union(Rect::from_min_max(Pos2::new(base.left(), 0.0), base.right_top())),
            Position::Right => base.union(Rect::from_min_max(base.right_top(), Pos2::new(WIN.x, base.bottom()))),
        }
    }

    // ---------- each frame ----------

    pub(crate) fn island(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        let pal = self.pal();
        let s = self.store.settings.clone();

        {
            let m = self.media.lock().unwrap();
            if m.playing || !m.available {
                self.paused_since = None;
            } else if self.paused_since.is_none() {
                self.paused_since = Some(Instant::now());
            }
        }

        let rest = self.rest();
        let card_h = self.card_height();
        if self.open {
            self.card_h = card_h;
        }
        let target = if self.open { self.card_rect(card_h) } else { self.rest_rect(&rest) };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let geo = self.anim.step(target, dt, s.reduce_motion);
        if !self.anim.settled() {
            ctx.request_repaint();
        }

        self.place_window(&ctx);
        let ppp = ctx.pixels_per_point();
        let zone = if s.hidden { None } else { Some(self.hover_zone(&rest, geo)) };
        *self.watch.zone.lock().unwrap() = zone.map(|z| {
            let z = z.translate(self.origin.to_vec2());
            Rect::from_min_max((z.min.to_vec2() * ppp).to_pos2(), (z.max.to_vec2() * ppp).to_pos2())
        });

        let radius = (geo.width().min(geo.height()) / 2.0).min(CARD_RADIUS);
        self.clip_window(&ctx, geo, radius, s.hidden);

        // Let the audio threads run only while their results are on screen.
        let show_vis = !self.open && rest == Rest::Music;
        self.audio.want_bands.store(show_vis && self.media.lock().unwrap().playing, Ordering::Relaxed);
        let call_live = self.open && self.tab == Tab::Call;
        self.audio.want_mic.store(call_live, Ordering::Relaxed);
        self.want_stats.store(self.open && self.tab == Tab::Widgets, Ordering::Relaxed);

        if s.hidden {
            return;
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            let p = ui.painter().clone();
            p.rect_filled(geo, radius, pal.body);
            p.rect_stroke(geo, radius, Stroke::new(1.0, pal.rim), StrokeKind::Inside);

            // How far along the way to the full card (1 = there).
            let card = self.card_rect(self.card_h);
            let k = (geo.width() / card.width()).min(geo.height() / card.height());
            let card_alpha = ((k - 0.82) / 0.16).clamp(0.0, 1.0);
            if pal.petals && geo.width() > 60.0 && geo.height() > 30.0 {
                let t = ui.input(|i| i.time);
                ui::petals(&p, geo, radius, t, pal.petal, 1.0);
                ctx.request_repaint_after(Duration::from_millis(33));
            }

            if card_alpha > 0.0 && (self.open || geo.width() > 300.0) {
                let mut inner = ui.new_child(UiBuilder::new().max_rect(geo).layout(egui::Layout::top_down(egui::Align::Min)));
                inner.set_clip_rect(geo);
                inner.set_opacity(card_alpha * card_alpha);
                // Content is laid out for the full-size card, anchored where the island is now.
                let laid = Rect::from_min_size(geo.min, card.size());
                self.card(&mut inner, laid, &pal);
            } else if !self.open {
                let r = self.rest_rect(&rest);
                let off = (geo.width() - r.width()).abs() + (geo.height() - r.height()).abs();
                let alpha = (1.0 - off / 30.0).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    let mut inner = ui.new_child(UiBuilder::new().max_rect(geo));
                    inner.set_clip_rect(geo);
                    inner.set_opacity(alpha);
                    self.rest_view(&mut inner, &rest, geo, &pal);
                }
            }
        });
    }

    /// Keep the window at the top centre (or right side) of the main screen.
    fn place_window(&mut self, ctx: &egui::Context) {
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1920.0, 1080.0));
        let origin = match self.store.settings.position {
            Position::Top => Pos2::new(((screen.x - WIN.x) / 2.0).round(), 0.0),
            Position::Right => Pos2::new(screen.x - WIN.x, ((screen.y - WIN.y) / 2.0).round()),
        };
        let key = [origin.x as i32, origin.y as i32, screen.x as i32, screen.y as i32];
        if self.placed != Some(key) {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(origin));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(WIN));
            self.placed = Some(key);
        }
        self.origin = origin;
    }

    /// Clip the window to the island's rounded shape so everything else is click-through.
    fn clip_window(&mut self, ctx: &egui::Context, geo: Rect, radius: f32, hidden: bool) {
        if self.hwnd.is_none() {
            self.hwnd = sys::own_window();
            if let Some(h) = self.hwnd {
                sys::plain_window(h);
            }
        }
        let Some(h) = self.hwnd else { return };
        let ppp = ctx.pixels_per_point();
        let px = |v: f32| (v * ppp).round() as i32;
        let region = if hidden { [0, 0, 0, 0, 0] } else { [px(geo.left()), px(geo.top()), px(geo.right()) + 1, px(geo.bottom()) + 1, px(radius * 2.0)] };
        if self.region != Some(region) {
            sys::set_round_region(h, region);
            self.region = Some(region);
        }
        // Leave the island out of its own screen recordings.
        if self.recording.is_some() != self.hidden_from_capture {
            self.hidden_from_capture = self.recording.is_some();
            sys::exclude_from_capture(h, self.hidden_from_capture);
        }
    }

    // ---------- resting views ----------

    fn rest_view(&mut self, ui: &mut Ui, rest: &Rest, r: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let upright = self.store.settings.position == Position::Right && r.height() > r.width();
        match rest {
            Rest::Slim => {}
            Rest::Music => {
                let art = if upright {
                    Rect::from_min_size(Pos2::new(r.center().x - 12.0, r.top() + 6.0), Vec2::splat(24.0))
                } else {
                    Rect::from_min_size(Pos2::new(r.left() + 12.0, r.top() + 6.0), Vec2::splat(24.0))
                };
                match &self.art {
                    Some(tex) => ui::image_fill(ui, tex, art, 6.0, Color32::WHITE),
                    None => {
                        p.rect_filled(art, 6.0, mix(pal.body, pal.accent, 0.2));
                        icons::at(&p, Icon::Music, art.center(), 13.0, fade(pal.accent, 0.8));
                    }
                }
                let vis = if upright {
                    Rect::from_center_size(Pos2::new(r.center().x, r.bottom() - 16.0), Vec2::new(18.0, 13.0))
                } else {
                    Rect::from_min_size(Pos2::new(r.right() - 13.0 - 18.0, r.center().y - 6.5), Vec2::new(18.0, 13.0))
                };
                let m = self.media.lock().unwrap().clone();
                if self.store.settings.title_in_pill && !upright {
                    let left = art.right() + 8.0;
                    ui::text(&p, Pos2::new(left, r.center().y), Align2::LEFT_CENTER, &m.title, theme::medium(12.0), pal.text, vis.left() - left - 8.0);
                }
                self.visualizer(ui, vis, m.playing, pal);
            }
            Rest::Recording => {
                let rec = self.recording.as_ref().map_or(0.0, |r| r.started.elapsed().as_secs_f64());
                let pulse = (ui.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
                let red = fade(theme::kind::RED, 0.55 + pulse * 0.45);
                let time = crate::media::fmt_time(rec);
                if upright {
                    p.circle_filled(Pos2::new(r.center().x, r.top() + 18.0), 5.0, red);
                    p.text(Pos2::new(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, time, theme::mono(10.0), pal.text);
                } else {
                    p.circle_filled(Pos2::new(r.left() + 18.0, r.center().y), 5.0, red);
                    p.text(Pos2::new(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, "REC", theme::semibold(11.5), pal.text);
                    p.text(Pos2::new(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, time, theme::mono(11.5), pal.text);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            Rest::Timer => {
                let left = self.focus.left().as_secs();
                let time = format!("{}:{:02}", left / 60, left % 60);
                let col = if self.focus.phase == FocusPhase::Break { theme::kind::GREEN } else { pal.accent };
                if upright {
                    icons::at(&p, Icon::Timer, Pos2::new(r.center().x, r.top() + 18.0), 15.0, col);
                    p.text(Pos2::new(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, time, theme::mono(10.0), pal.text);
                } else {
                    icons::at(&p, Icon::Timer, Pos2::new(r.left() + 20.0, r.center().y), 15.0, col);
                    let label = if self.focus.phase == FocusPhase::Break { "Break" } else { "Focus" };
                    p.text(Pos2::new(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, label, theme::semibold(11.5), pal.text);
                    p.text(Pos2::new(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, time, theme::mono(11.5), pal.text);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            Rest::Hud(h) => self.hud_view(&p, h, r, pal),
            Rest::Pop => {
                let Some((item, _)) = self.pop.clone() else { return };
                let icon = Rect::from_min_size(Pos2::new(r.left() + 12.0, r.center().y - 16.0), Vec2::splat(32.0));
                self.log_icon(ui, &item, icon, pal);
                let x = icon.right() + 10.0;
                let w = r.right() - 18.0 - x;
                ui::text(&p, Pos2::new(x, r.top() + 12.0), Align2::LEFT_TOP, &item.app, theme::medium(10.5), pal.dim, w);
                ui::text(&p, Pos2::new(x, r.top() + 24.0), Align2::LEFT_TOP, &item.title, theme::semibold(12.5), pal.text, w);
                if !item.body.is_empty() {
                    let body = item.body.replace('\n', " ");
                    let tw = ui::text_width(&p, &item.title, theme::semibold(12.5)).min(w);
                    ui::text(&p, Pos2::new(x + tw + 6.0, r.top() + 24.0), Align2::LEFT_TOP, &body, theme::sans(12.0), pal.dim, w - tw - 6.0);
                }
            }
        }
    }

    fn hud_view(&self, p: &egui::Painter, h: &Hud, r: Rect, pal: &Palette) {
        match h {
            Hud::Volume => {
                let a = self.audio.snapshot();
                let icon = if a.muted || a.volume < 0.005 { Icon::VolumeOff } else { Icon::Volume };
                icons::at(p, icon, Pos2::new(r.left() + 20.0, r.center().y), 15.0, pal.text);
                let bar = Rect::from_min_max(Pos2::new(r.left() + 38.0, r.center().y - 2.0), Pos2::new(r.right() - 50.0, r.center().y + 2.0));
                p.rect_filled(bar, 2.0, pal.chip);
                let v = if a.muted { 0.0 } else { a.volume };
                p.rect_filled(Rect::from_min_max(bar.min, Pos2::new(bar.left() + bar.width() * v, bar.bottom())), 2.0, pal.accent);
                p.text(Pos2::new(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, format!("{:.0}", v * 100.0), theme::mono(11.5), pal.text);
            }
            Hud::Lock(name, on) => {
                icons::at(p, Icon::Keyboard, Pos2::new(r.left() + 20.0, r.center().y), 15.0, pal.text);
                p.text(Pos2::new(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, *name, theme::semibold(12.0), pal.text);
                let (label, col) = if *on { ("ON", pal.accent) } else { ("OFF", pal.dim) };
                p.text(Pos2::new(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, label, theme::mono(11.0), col);
            }
            Hud::Message(icon, text) => {
                icons::at(p, *icon, Pos2::new(r.left() + 20.0, r.center().y), 15.0, pal.accent);
                ui::text(p, Pos2::new(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, text, theme::semibold(12.0), pal.text, r.width() - 52.0);
            }
        }
    }

    /// The pill's visualizer: four columns of pixels (or bars), driven by what
    /// the PC is playing, or a gentle made-up rhythm when that can't be heard.
    pub(crate) fn visualizer(&self, ui: &Ui, rect: Rect, playing: bool, pal: &Palette) {
        let p = ui.painter();
        let t = ui.input(|i| i.time) as f32;
        let heard = *self.audio.bands.lock().unwrap();
        let live = heard.iter().any(|v| *v > 0.02);
        let level = |i: usize| -> f32 {
            if !playing {
                return 0.0;
            }
            if live {
                heard[i]
            } else {
                let ph = [0.0, 1.7, 0.9, 2.6][i];
                let sp = [7.0, 9.0, 6.0, 8.0][i];
                0.35 + 0.65 * ((t * sp + ph).sin() * 0.5 + 0.5) * ((t * 1.3 + ph).cos() * 0.3 + 0.7)
            }
        };
        for i in 0..4 {
            let x = rect.left() + i as f32 * 5.0;
            match self.store.settings.visualizer {
                Visualizer::Pixels => {
                    let n = if playing { (level(i) * 3.0).ceil().clamp(1.0, 3.0) as usize } else { 1 };
                    for k in 0..n {
                        let y = rect.bottom() - 3.0 - k as f32 * 5.0;
                        p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::splat(3.0)), 0.5, pal.accent);
                    }
                }
                Visualizer::Bars => {
                    let h = 3.0 + level(i) * (rect.height() - 3.0);
                    p.rect_filled(Rect::from_min_max(Pos2::new(x, rect.bottom() - h), Pos2::new(x + 3.0, rect.bottom())), 1.5, pal.accent);
                }
            }
        }
        if playing {
            ui.ctx().request_repaint_after(Duration::from_millis(66));
        }
    }

    // ---------- the open card ----------

    fn card(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        // The music tab paints its album-colour backdrop under everything else.
        if self.tab == Tab::Music {
            self.music_backdrop(ui, card, pal);
        }
        self.tab_row(ui, card, pal);
        match self.tab {
            Tab::Music => self.music_tab(ui, card, pal),
            Tab::Notifications => self.notes_tab(ui, card, pal),
            Tab::Files => self.files_tab(ui, card, pal),
            Tab::Clipboard => self.clips_tab(ui, card, pal),
            Tab::Widgets => self.widgets_tab(ui, card, pal),
            Tab::Controls => self.controls_tab(ui, card, pal),
            Tab::Launcher => self.launcher_tab(ui, card, pal),
            Tab::Call => self.call_tab(ui, card, pal),
        }
    }

    /// Icons 22 px apart, centred on the card, a divider, then the gear.
    fn tab_row(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let tabs: Vec<Tab> = Tab::ALL.into_iter().filter(|t| self.store.settings.panel_on(*t)).collect();
        let y = card.top() + theme::TAB_ROW_Y;
        let n = tabs.len() as f32;
        let width = (n - 1.0).max(0.0) * theme::TAB_STEP + 33.0;
        let start = card.center().x - width / 2.0;
        let p = ui.painter().clone();
        for (i, tab) in tabs.iter().enumerate() {
            let c = Pos2::new(start + i as f32 * theme::TAB_STEP, y);
            let r = ui::hit(ui, Rect::from_center_size(c, Vec2::new(20.0, 22.0)), ("tab", i));
            let on = *tab == self.tab;
            let col = if on { pal.icon_on } else if r.hovered() { mix(pal.icon_off, pal.icon_on, 0.6) } else { pal.icon_off };
            icons::at(&p, tab_icon(*tab), c, 14.0, col);
            if on {
                p.circle_filled(Pos2::new(c.x, y + 10.5), 1.5, pal.accent);
            }
            if r.clicked() && !on {
                self.tab = *tab;
                self.store.settings.last_tab = *tab;
                if *tab != Tab::Call {
                    self.camera = None;
                }
            }
        }
        let last = start + (n - 1.0).max(0.0) * theme::TAB_STEP;
        let div = last + 16.5;
        p.line_segment([Pos2::new(div, y - 6.0), Pos2::new(div, y + 6.0)], Stroke::new(1.0, pal.divider.gamma_multiply(1.6)));
        let gear = Pos2::new(last + 33.0, y);
        let r = ui::hit(ui, Rect::from_center_size(gear, Vec2::new(20.0, 22.0)), "gear");
        icons::at(&p, Icon::Gear, gear, 13.0, if r.hovered() { pal.icon_on } else { pal.icon_off });
        if r.clicked() {
            self.settings_open = true;
            ui.ctx().send_viewport_cmd_to(crate::settings_win::viewport_id(), egui::ViewportCommand::Focus);
        }
    }
}

pub fn tab_icon(t: Tab) -> Icon {
    match t {
        Tab::Music => Icon::Music,
        Tab::Notifications => Icon::Bell,
        Tab::Files => Icon::Folder,
        Tab::Clipboard => Icon::Clipboard,
        Tab::Widgets => Icon::Grid,
        Tab::Controls => Icon::Sliders,
        Tab::Launcher => Icon::Apps,
        Tab::Call => Icon::Headphones,
    }
}
