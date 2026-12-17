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

/// The curved shoulders beside a notch.
const SHOULDER: f32 = 9.0;

/// What the island shows while the card is closed.
#[derive(Clone, PartialEq, Debug)]
pub enum Rest {
    Slim,
    Music,
    Recording,
    Timer,
    Pop,
    Hud(Hud),
    Pet(crate::pet::Pet),
    /// Another app has the microphone: a call, with its timer.
    Call,
    /// A browser download in progress.
    Download,
    /// A coding agent working on a turn.
    Agent,
    /// OBS recording or live, with the time and scene.
    Obs,
    /// A new stream chat message, for a few seconds.
    Chat,
    /// The gamer overlay: a slim strip of CPU, GPU, RAM, network and the time.
    Overlay,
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
    /// One frame of a spring with natural frequency `omega` and damping `zeta`.
    fn step(&mut self, target: Rect, dt: f32, (omega, zeta): (f32, f32)) -> Rect {
        let t = [target.left(), target.top(), target.width(), target.height()];
        if !self.started {
            self.cur = t;
            self.started = true;
        }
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
        Rect::from_min_size(
            Pos2::new(self.cur[0], self.cur[1]),
            Vec2::new(self.cur[2].max(1.0), self.cur[3].max(1.0)),
        )
    }

    pub(crate) fn settled(&self) -> bool {
        self.vel.iter().all(|v| *v == 0.0)
    }
}

impl Brim {
    // ---------- motion ----------

    /// Motion is reduced by the setting, or by Windows' "Animation effects" being off.
    pub(crate) fn reduced(&self) -> bool {
        self.store.settings.reduce_motion || !self.windows_animates
    }

    /// Closing back to the pill: critically damped, about half-way in 105 ms and
    /// settled by ~280 ms at Normal speed, as measured on the reference.
    fn close_spring(&self) -> (f32, f32) {
        (self.spring().0 * 16.0 / 15.0, 1.0)
    }

    /// The island's spring: frequency from Animation speed, damping from Motion.
    fn spring(&self) -> (f32, f32) {
        use crate::store::{AnimSpeed, Motion};
        let s = &self.store.settings;
        let omega = 15.0
            * match s.anim_speed {
                AnimSpeed::Relaxed => 0.72,
                AnimSpeed::Normal => 1.0,
                AnimSpeed::Quick => 1.4,
            };
        let zeta = if self.reduced() {
            1.0
        } else {
            match s.motion {
                Motion::Fluid => 0.74,
                Motion::Balanced => 0.86,
                Motion::BatterySaver => 1.0,
            }
        };
        (omega, zeta)
    }

    /// Ask for the next animation frame at the rate Motion allows.
    pub(crate) fn next_frame(&self, ctx: &egui::Context) {
        match self.store.settings.motion {
            crate::store::Motion::Fluid => ctx.request_repaint(),
            crate::store::Motion::Balanced => ctx.request_repaint_after(Duration::from_millis(16)),
            crate::store::Motion::BatterySaver => {
                ctx.request_repaint_after(Duration::from_millis(33))
            }
        }
    }

    /// Seconds for looping effects (visualizer, progress bars, ambience):
    /// stands still when motion is reduced, runs at half pace on Battery saver.
    pub(crate) fn motion_time(&self, ui: &egui::Ui) -> f64 {
        if self.reduced() {
            return 0.0;
        }
        let t = ui.input(|i| i.time);
        if self.store.settings.motion == crate::store::Motion::BatterySaver {
            t * 0.5
        } else {
            t
        }
    }

    // ---------- opening and closing ----------

    /// A due reminder is on the island; it waits for Snooze or Done instead of
    /// opening the card on hover.
    pub(crate) fn reminder_pop(&self) -> bool {
        self.pop
            .as_ref()
            .is_some_and(|(item, _)| item.kind == crate::store::LogKind::Reminder)
    }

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
        if self.pinned_open {
            return;
        }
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
        if self.store.settings.hidden || self.fullscreen_hides() {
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
            } else if inside && !self.reminder_pop() {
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
        let s = &self.store.settings;
        if self.call_since.is_some() && s.call_activity {
            return Rest::Call;
        }
        if s.download_activity && self.watch.download.lock().unwrap().is_some() {
            return Rest::Download;
        }
        if s.obs_on && self.obs.lock().unwrap().connected && {
            let o = self.obs.lock().unwrap();
            o.recording.is_some() || o.streaming.is_some()
        } {
            return Rest::Obs;
        }
        if s.agents_on && self.agents.iter().any(|a| a.active()) {
            return Rest::Agent;
        }
        if s.chat_on_island && self.newest_chat().is_some() {
            return Rest::Chat;
        }
        if self.overlay_on() {
            return Rest::Overlay;
        }
        let covered = (self.store.settings.slim_when_covered
            && self.watch.covered.load(Ordering::Relaxed))
            || self.app_rule() == Some(crate::store::RuleAction::Slim);
        if covered {
            return Rest::Slim;
        }
        let m = self.media.lock().unwrap();
        let recent = m.playing
            || self
                .paused_since
                .is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        if m.available && recent {
            return Rest::Music;
        }
        drop(m);
        if self.focus.phase != FocusPhase::Idle {
            return Rest::Timer;
        }
        if let Some(pet) = self.store.settings.pet {
            return Rest::Pet(pet);
        }
        Rest::Slim
    }

    fn rest_rect(&self, rest: &Rest) -> Rect {
        let s = &self.store.settings;
        let gap = s.edge_gap;
        let size = |w: f32, h: f32| Vec2::new(w, h);
        match self.place() {
            Position::Top => {
                let cx = WIN.x / 2.0;
                let gap = if self.notch() { 0.0 } else { gap };
                let (sz, top) = match rest {
                    Rest::Slim => (size(SLIM_TOP.0, SLIM_TOP.1), 0.0),
                    Rest::Overlay => (size(330.0, 22.0), gap.min(4.0)),
                    Rest::Pop => (size(340.0, 56.0), gap),
                    Rest::Music if self.pill_lyric().is_some() => (size(340.0, PILL.1), gap),
                    Rest::Download | Rest::Chat | Rest::Hud(Hud::Message(..)) => {
                        (size(340.0, PILL.1), gap)
                    }
                    Rest::Obs | Rest::Agent => (size(280.0, PILL.1), gap),
                    _ => (size(PILL.0, PILL.1), gap),
                };
                Rect::from_min_size(Pos2::new(cx - sz.x / 2.0, top), sz)
            }
            Position::Right | Position::Left => {
                let cy = WIN.y / 2.0;
                let (sz, right) = match rest {
                    Rest::Slim => (size(SLIM_SIDE.0, SLIM_SIDE.1), WIN.x),
                    Rest::Pop => (size(340.0, 56.0), WIN.x - gap),
                    Rest::Hud(_) => (size(PILL.0, PILL.1), WIN.x - gap),
                    _ => (size(PILL.1, 96.0), WIN.x - gap),
                };
                self.side(Rect::from_min_size(
                    Pos2::new(right - sz.x, cy - sz.y / 2.0),
                    sz,
                ))
            }
        }
    }

    /// The Notch shape: flush with the top edge, square on top, with shoulders.
    pub(crate) fn notch(&self) -> bool {
        self.store.settings.notch && self.place() == Position::Top
    }

    /// Side layouts are worked out for the right; the left is their mirror image.
    fn side(&self, r: Rect) -> Rect {
        if self.place() != Position::Left {
            return r;
        }
        Rect::from_min_max(
            Pos2::new(WIN.x - r.right(), r.top()),
            Pos2::new(WIN.x - r.left(), r.bottom()),
        )
    }

    pub(crate) fn card_height(&self) -> f32 {
        let tall = (self.tab == Tab::Call && self.camera.is_some())
            || (self.tab == Tab::Files && (self.share.is_some() || self.share_error.is_some()));
        if tall { TALL } else { self.tab.height() }
    }

    /// Where the island sits: its own position, except that a Brim taskbar down
    /// the same side moves it to the top, so the two never meet.
    pub(crate) fn place(&self) -> Position {
        let s = &self.store.settings;
        let side = match s.bar_position {
            1 => Some(Position::Left),
            2 => Some(Position::Right),
            _ => None,
        };
        if s.brim_taskbar && side == Some(s.position) {
            Position::Top
        } else {
            s.position
        }
    }

    fn card_rect(&self, h: f32) -> Rect {
        let s = &self.store.settings;
        match self.place() {
            Position::Top => Rect::from_min_size(
                Pos2::new(
                    (WIN.x - CARD_W) / 2.0,
                    if self.notch() { 0.0 } else { s.edge_gap },
                ),
                Vec2::new(CARD_W, h),
            ),
            Position::Right | Position::Left => self.side(Rect::from_min_size(
                Pos2::new(WIN.x - s.edge_gap - CARD_W, (WIN.y - h) / 2.0),
                Vec2::new(CARD_W, h),
            )),
        }
    }

    /// Where hovering counts, around a resting island (window coordinates).
    fn hover_zone(&self, rest: &Rest, rect: Rect) -> Rect {
        if self.open {
            return rect.expand(6.0);
        }
        match (self.place(), rest) {
            (Position::Top, Rest::Slim) => {
                Rect::from_center_size(Pos2::new(WIN.x / 2.0, 9.0), Vec2::new(232.0, 18.0))
            }
            (Position::Right | Position::Left, Rest::Slim) => self.side(Rect::from_center_size(
                Pos2::new(WIN.x - 23.0, WIN.y / 2.0),
                Vec2::new(46.0, 164.0),
            )),
            _ => rect.expand(4.0),
        }
    }

    /// Stretch a hover zone to the screen edge the island sits on, so the pointer
    /// pushed against the edge still counts (also while the card grows open,
    /// when the island is scaled away from the edge).
    fn reach_edge(&self, base: Rect) -> Rect {
        match self.place() {
            Position::Top => base.union(Rect::from_min_max(
                Pos2::new(base.left(), 0.0),
                base.right_top(),
            )),
            Position::Right => base.union(Rect::from_min_max(
                base.right_top(),
                Pos2::new(WIN.x, base.bottom()),
            )),
            Position::Left => base.union(Rect::from_min_max(
                Pos2::new(0.0, base.top()),
                base.left_bottom(),
            )),
        }
    }

    // ---------- each frame ----------

    pub(crate) fn island(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        self.sync_backdrop(&ctx);
        let pal = self.pal();
        let mut s = self.store.settings.clone();
        // Out of the way of full-screen games, videos and slideshows.
        s.hidden |= self.fullscreen_hides();
        if s.reverse_scroll {
            // Every list, tab strip and slider in the island reads these.
            ctx.input_mut(|i| i.smooth_scroll_delta = -i.smooth_scroll_delta);
        }
        // The wheel over the closed island turns the volume, a step a notch.
        let wheel = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| {
                    if let egui::Event::MouseWheel { delta, .. } = e {
                        Some(delta.y)
                    } else {
                        None
                    }
                })
                .sum::<f32>()
        }) * if s.reverse_scroll { -1.0 } else { 1.0 };
        if !self.open && wheel != 0.0 && self.watch.inside.load(Ordering::Relaxed) {
            let v = {
                let mut a = self.audio.state.lock().unwrap();
                a.volume = (a.volume + wheel.signum() * 0.04).clamp(0.0, 1.0);
                a.volume
            };
            self.audio.send(crate::audio::AudioCmd::SetVolume(v));
            if s.volume_hud {
                self.hud = Some((crate::Hud::Volume, Instant::now()));
            }
        }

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
        let target = if self.open {
            self.card_rect(card_h)
        } else {
            self.rest_rect(&rest)
        };
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        // Shrinking back from the card: the reference closes without a bounce.
        let closing = !self.open && self.anim.cur[3] > target.height() + 4.0;
        let spring = if closing {
            self.close_spring()
        } else {
            self.spring()
        };
        let raw = self.anim.step(target, dt, spring);
        if !self.anim.settled() {
            self.next_frame(&ctx);
        }
        let card = self.card_rect(self.card_h);
        // Opening: the whole card, content and all, grows from the pill's width
        // about its top centre (the reference is at 0.95 of full size ~150 ms in).
        let (geo, grow) = if self.open && !self.anim.settled() {
            (card, (raw.width() / card.width()).clamp(0.05, 1.1))
        } else {
            (raw, 1.0)
        };
        let anchor = Pos2::new(card.center().x, card.top()).to_vec2();
        let grow_xf = egui::emath::TSTransform::new(anchor * (1.0 - grow), grow);
        let xf = self.open_transform(raw, card_h, &rest) * grow_xf;
        ctx.set_transform_layer(root.layer_id(), xf);
        // Where the island really is in the window, after that transform.
        let shown = xf * geo;

        self.place_window(&ctx);
        let ppp = ctx.pixels_per_point();
        let zone = if s.hidden {
            None
        } else {
            Some(self.reach_edge(xf * self.hover_zone(&rest, geo)))
        };
        *self.watch.zone.lock().unwrap() = zone.map(|z| {
            let z = z.translate(self.origin.to_vec2());
            Rect::from_min_max(
                (z.min.to_vec2() * ppp).to_pos2(),
                (z.max.to_vec2() * ppp).to_pos2(),
            )
        });

        // Closing: 0 at the full card, 1 back at the pill.
        let gone = if closing {
            let r = self.rest_rect(&rest);
            (1.0 - (geo.width() - r.width()) / (card.width() - r.width()).max(1.0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // While closing, the corners round off into a capsule as the card shrinks.
        let round = (geo.width().min(geo.height()) / 2.0).min(CARD_RADIUS + geo.height() * gone);
        let radius = round * s.corners.clamp(0.0, 1.0);
        // A notch touches the screen's top edge: square there, shoulders beside it.
        let flush = self.notch() && geo.top() < 0.5;
        let corners = if flush {
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: radius as u8,
                se: radius as u8,
            }
        } else {
            egui::CornerRadius::same(radius as u8)
        };
        // Hidden until hover: nothing shows at rest, but the hover zone above still
        // opens the card. Pop-ups, a call, recording or a download still show.
        let peek = s.hidden_until_hover
            && !self.open
            && self.anim.settled()
            && matches!(rest, Rest::Slim | Rest::Music | Rest::Timer | Rest::Pet(_));
        self.clip_window(&ctx, shown, radius * xf.scaling, s.hidden || peek);

        // Let the audio threads run only while their results are on screen.
        let show_vis = !self.open && rest == Rest::Music;
        self.audio.want_bands.store(
            show_vis && self.media.lock().unwrap().playing,
            Ordering::Relaxed,
        );
        let call_live = self.open && self.tab == Tab::Call;
        self.audio.want_mic.store(call_live, Ordering::Relaxed);
        self.want_stats.store(
            (self.open && self.tab == Tab::Widgets) || (!self.open && rest == Rest::Overlay),
            Ordering::Relaxed,
        );

        if s.hidden || peek {
            return;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(root, |ui| {
                let p = ui.painter().clone();
                let strip_bg = self.strip_bg(&rest);
                self.paint_shape(ui, geo, Some(shown), corners, radius, flush, strip_bg, &pal);

                // The card's content: fading in as it grows on open; on close it
                // stays put at full size, clipped by the shrinking shape, fading out.
                let card_alpha = if self.open {
                    ((grow - 0.4) / 0.45).clamp(0.0, 1.0)
                } else if closing {
                    (1.0 - gone).powi(2)
                } else {
                    0.0
                };
                // Only in the card: the reference's resting pill has none.
                if pal.ambience != theme::Ambience::None
                    && geo.width() > 60.0
                    && geo.height() > 60.0
                    && !self.reduced()
                {
                    let t = self.motion_time(ui);
                    ui::ambience(&p, pal.ambience, geo, radius, t, 1.0);
                    ctx.request_repaint_after(Duration::from_millis(33));
                }

                if card_alpha > 0.02 {
                    let mut inner = ui.new_child(
                        UiBuilder::new()
                            .max_rect(geo)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    inner.set_clip_rect(geo);
                    inner.set_opacity(card_alpha);
                    self.card(&mut inner, card, &pal);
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
                self.sensor_dots(&p, geo);
            });
    }

    /// 0 black, 1 the island's own colour, 2 none: the strip's own background setting.
    fn strip_bg(&self, rest: &Rest) -> u8 {
        if !self.open && *rest == Rest::Overlay {
            self.store.settings.overlay_bg
        } else {
            1
        }
    }

    /// The island's body, shoulders and rim. `shown` (where it sits in the window)
    /// shows the glass copy behind it; without it glass is drawn in its plain colour.
    #[allow(clippy::too_many_arguments)]
    fn paint_shape(&self, ui: &Ui, geo: Rect, shown: Option<Rect>, corners: egui::CornerRadius, radius: f32, flush: bool, strip_bg: u8, pal: &Palette) {
        let p = ui.painter().clone();
        match (&self.backdrop_tex, shown.filter(|_| pal.glass)) {
            _ if strip_bg == 0 => {
                p.rect_filled(geo, corners, Color32::BLACK);
            }
            _ if strip_bg == 2 => {}
            (Some((_, tex)), Some(shown)) => {
                // The copy covers the whole window; show the part under the island.
                let uv = Rect::from_min_max(
                    (shown.min.to_vec2() / WIN).to_pos2(),
                    (shown.max.to_vec2() / WIN).to_pos2(),
                );
                egui::Image::new((tex.id(), geo.size()))
                    .uv(uv)
                    .corner_radius(corners)
                    .paint_at(ui, geo);
                // A soft light along the top edge, like the bend of glass.
                let shine = Rect::from_min_max(
                    geo.min,
                    Pos2::new(geo.right(), geo.top() + (geo.height() * 0.45).min(40.0)),
                );
                p.add(ui::vertical_fade(
                    shine,
                    radius,
                    Color32::from_white_alpha(
                        if self.backdrop_lum > crate::theme::BRIGHT {
                            30
                        } else {
                            16
                        },
                    ),
                ));
            }
            _ => {
                p.rect_filled(geo, corners, pal.body);
            }
        }
        if flush && strip_bg != 2 {
            p.add(ui::shoulders(
                geo,
                SHOULDER,
                if strip_bg == 0 {
                    Color32::BLACK
                } else {
                    pal.body
                },
            ));
        }
        p.rect_stroke(geo, corners, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
    }

    /// Green while another app has the camera, orange for the microphone.
    fn sensor_dots(&self, p: &egui::Painter, geo: Rect) {
        if !self.open && self.store.settings.sensor_dot && geo.width() > 40.0 {
            let w = &self.watch;
            let dots: Vec<Color32> = [
                (w.cam_busy.load(Ordering::Relaxed), theme::kind::GREEN),
                (w.mic_busy.load(Ordering::Relaxed), theme::kind::ORANGE),
            ]
            .into_iter()
            .filter_map(|(on, c)| on.then_some(c))
            .collect();
            let upright = geo.height() > geo.width();
            for (i, c) in dots.into_iter().enumerate() {
                let off = i as f32 * 7.0;
                let at = if upright {
                    Pos2::new(geo.center().x - 3.5 + off, geo.bottom() - 7.0)
                } else {
                    Pos2::new(geo.right() - 7.0, geo.center().y - 3.5 + off)
                };
                p.circle_filled(at, 2.5, c);
            }
        }
    }

    /// The newest chat message if it came in the last few seconds.
    fn newest_chat(&self) -> Option<crate::chat::Message> {
        let c = self.chat.lock().unwrap();
        let hold = if self.store.settings.keep_notices_longer {
            10
        } else {
            5
        };
        c.recent
            .back()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(hold))
            .map(|(m, _)| m.clone())
    }

    /// What a per-app rule says for the app in front, if one does.
    fn app_rule(&self) -> Option<crate::store::RuleAction> {
        let front = self.watch.front.lock().unwrap();
        self.store
            .settings
            .app_rules
            .iter()
            .find(|r| !r.app.trim().is_empty() && front.eq_ignore_ascii_case(r.app.trim()))
            .map(|r| r.what)
    }

    /// The gamer overlay shows: in games (or any full-screen app, or always), at the top.
    fn overlay_on(&self) -> bool {
        let s = &self.store.settings;
        let w = &self.watch;
        s.gamer_overlay
            && self.place() == Position::Top
            && (s.overlay_everywhere
                || if s.overlay_any_fullscreen {
                    w.fullscreen.load(Ordering::Relaxed)
                } else {
                    w.game.load(Ordering::Relaxed)
                })
    }

    fn fullscreen_hides(&self) -> bool {
        !self.open && self.front_hides(self.here())
    }

    /// Does the front app put away the island on screen `on` (None: any screen)?
    fn front_hides(&self, on: Option<[i32; 4]>) -> bool {
        let hides = self.app_rule() == Some(crate::store::RuleAction::Hide)
            || (!self.overlay_on()
                && self.store.settings.hide_fullscreen
                && self.watch.fullscreen.load(Ordering::Relaxed));
        // Every screen: only the island on the front window's screen makes way.
        hides && (on.is_none() || sys::foreground_screen() == on)
    }

    /// Every screen: the screen the island's own window is on (else None).
    fn here(&self) -> Option<[i32; 4]> {
        if !self.store.settings.every_screen {
            return None;
        }
        let all = sys::monitors();
        self.every_at.filter(|r| all.contains(r)).or(all.first().copied())
    }

    /// Every screen: a resting island on each of the other screens, drawn like
    /// the real one but click-through. The pointer reaching one moves the real
    /// island there (`place_window`), which then opens as usual.
    pub(crate) fn island_twins(&mut self, ctx: &egui::Context) {
        let s = self.store.settings.clone();
        let all = sys::monitors();
        let here = self.here();
        let rest = self.rest();
        let peek = s.hidden_until_hover
            && matches!(rest, Rest::Slim | Rest::Music | Rest::Timer | Rest::Pet(_));
        if !s.every_screen || s.hidden || peek || all.len() < 2 {
            self.twin_placed.clear();
            return;
        }
        let pal = self.pal();
        let card_h = self.card_height();
        for m in all {
            if Some(m) == here || self.front_hides(Some(m)) {
                self.twin_placed.remove(&m);
                continue;
            }
            let title = format!("Brim island {},{}", m[0], m[1]);
            let builder = egui::ViewportBuilder::default()
                .with_title(&title)
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_mouse_passthrough(true)
                .with_inner_size(WIN);
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of(("brim-twin", m)),
                builder,
                |ui, _| {
                    let ctx = ui.ctx().clone();
                    let ppp = ctx.pixels_per_point();
                    let at = Vec2::new(m[0] as f32, m[1] as f32) / ppp;
                    let size = Vec2::new((m[2] - m[0]) as f32, (m[3] - m[1]) as f32) / ppp;
                    let origin = self.origin_in(at, size);
                    // As the real one: up by the window's 1 px top frame.
                    let h = sys::own_window_titled(&title);
                    let off = h.map_or((0, 0), sys::client_offset);
                    let key = [origin.x as i32, origin.y as i32, (ppp * 1000.0) as i32, off.0 * 100 + off.1];
                    if self.twin_placed.get(&m) != Some(&key) {
                        let outer = origin - Vec2::new(off.0 as f32, off.1 as f32) / ppp;
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(outer));
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(WIN));
                        // Until the window exists (its first frame), try again next time.
                        if let Some(h) = h {
                            sys::plain_window(h);
                            self.twin_placed.insert(m, key);
                        }
                    }
                    let geo = self.rest_rect(&rest);
                    let xf = self.open_transform(geo, card_h, &rest);
                    ctx.set_transform_layer(ui.layer_id(), xf);
                    let radius = (geo.width().min(geo.height()) / 2.0).min(CARD_RADIUS)
                        * s.corners.clamp(0.0, 1.0);
                    let flush = self.notch() && geo.top() < 0.5;
                    let corners = if flush {
                        egui::CornerRadius {
                            nw: 0,
                            ne: 0,
                            sw: radius as u8,
                            se: radius as u8,
                        }
                    } else {
                        egui::CornerRadius::same(radius as u8)
                    };
                    let strip_bg = self.strip_bg(&rest);
                    self.paint_shape(ui, geo, None, corners, radius, flush, strip_bg, &pal);
                    let mut inner = ui.new_child(UiBuilder::new().max_rect(geo));
                    inner.set_clip_rect(geo);
                    self.rest_view(&mut inner, &rest, geo, &pal);
                    self.sensor_dots(ui.painter(), geo);
                },
            );
        }
    }

    /// Open size: while the zoom includes it (`big`), shrink the island back by
    /// it at rest and let it grow to full size as the card opens. Scaled about
    /// the point of the window that stays put on screen when the zoom changes,
    /// so the resting pill looks exactly as it does without Open size.
    fn open_transform(&self, geo: Rect, card_h: f32, rest: &Rest) -> egui::emath::TSTransform {
        let f = self.open_scale();
        if !self.big || (f - 1.0).abs() < 0.001 {
            return egui::emath::TSTransform::IDENTITY;
        }
        let (from, to) = (self.rest_rect(rest), self.card_rect(card_h));
        let span = to.height() - from.height();
        let open = if span.abs() > 1.0 {
            (geo.height() - from.height()) / span
        } else {
            (geo.width() - from.width()) / (to.width() - from.width()).max(1.0)
        }
        .clamp(0.0, 1.0);
        let s = 1.0 / f + (1.0 - 1.0 / f) * open;
        let side = self.store.settings.side_height.clamp(0.0, 1.0);
        let anchor = match self.place() {
            Position::Top => match self.store.settings.top_align {
                1 => Pos2::ZERO,
                2 => Pos2::new(WIN.x, 0.0),
                _ => Pos2::new(WIN.x / 2.0, 0.0),
            },
            Position::Right => Pos2::new(WIN.x, WIN.y * side),
            Position::Left => Pos2::new(0.0, WIN.y * side),
        };
        egui::emath::TSTransform::new(anchor.to_vec2() * (1.0 - s), s)
    }

    /// Where the island's window goes on a screen at `at`, `screen` big (points).
    fn origin_in(&self, at: Vec2, screen: Vec2) -> Pos2 {
        at.to_pos2()
            + match self.place() {
                Position::Top => match self.store.settings.top_align {
                    1 => Vec2::ZERO,
                    2 => Vec2::new(screen.x - WIN.x, 0.0),
                    _ => Vec2::new(((screen.x - WIN.x) / 2.0).round(), 0.0),
                },
                Position::Right => Vec2::new(
                    screen.x - WIN.x,
                    ((screen.y - WIN.y) * self.store.settings.side_height.clamp(0.0, 1.0)).round(),
                ),
                Position::Left => Vec2::new(
                    0.0,
                    ((screen.y - WIN.y) * self.store.settings.side_height.clamp(0.0, 1.0)).round(),
                ),
            }
    }

    /// Keep the window at the top centre (or a side) of the chosen screen.
    fn place_window(&mut self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();
        // The chosen screen in points; a missing one (unplugged) falls back to the main screen.
        let all = sys::screens();
        let main = all.iter().find(|m| m.0).or(all.first()).map(|m| m.1);
        let pick = if self.store.settings.every_screen {
            // The resting island goes to the screen the pointer is on; open, it stays put.
            if !self.open
                && self.anim.settled()
                && let Some((x, y)) = sys::cursor_pos()
                && let Some(m) = all
                    .iter()
                    .find(|m| x >= m.1[0] && x < m.1[2] && y >= m.1[1] && y < m.1[3])
            {
                self.every_at = Some(m.1);
            }
            self.every_at.filter(|r| all.iter().any(|m| m.1 == *r))
        } else {
            self.store
                .settings
                .screen
                .checked_sub(1)
                .and_then(|i| all.get(i))
                .map(|m| m.1)
        };
        let (at, screen) = match pick.or(main).as_ref() {
            Some(m) => (
                Vec2::new(m[0] as f32, m[1] as f32) / ppp,
                Vec2::new((m[2] - m[0]) as f32, (m[3] - m[1]) as f32) / ppp,
            ),
            None => (
                Vec2::ZERO,
                ctx.input(|i| i.viewport().monitor_size)
                    .unwrap_or(Vec2::new(1920.0, 1080.0)),
            ),
        };
        let origin = self.origin_in(at, screen);
        // The zoom (Open size) changes the window's size in pixels.
        // The window's 1 px top frame would put everything 1 px low: move the
        // window up by it, so what Brim draws lands where it measures.
        let off = self.hwnd.map_or((0, 0), sys::client_offset);
        let key = [
            origin.x as i32,
            origin.y as i32,
            screen.x as i32,
            screen.y as i32,
            (ppp * 1000.0) as i32,
            off.0 * 100 + off.1,
        ];
        if self.placed != Some(key) {
            let outer = origin - Vec2::new(off.0 as f32, off.1 as f32) / ppp;
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(outer));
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
        // The region is in window pixels, which start above the drawing area.
        let (ox, oy) = sys::client_offset(h);
        let flush = self.notch() && geo.top() < 0.5;
        let region = if hidden {
            [0; 6]
        } else {
            [
                px(geo.left()) + ox,
                px(geo.top()) + oy,
                px(geo.right()) + 1 + ox,
                px(geo.bottom()) + 1 + oy,
                px(radius * 2.0),
                if flush { px(SHOULDER) } else { 0 },
            ]
        };
        if self.region != Some(region) {
            sys::set_round_region(h, region);
            self.region = Some(region);
        }
        // Leave the island out of its own screen recordings, and out of the
        // screen copy that see-through surfaces blur.
        // Glass hides the island so its own blur can't copy it, except while frozen.
        let hide = self.store.settings.surface.glass_tint().is_some() && !self.glass_frozen();
        if hide != self.hidden_from_capture {
            self.hidden_from_capture = hide;
            sys::exclude_from_capture(h, self.hidden_from_capture);
        }
    }

    /// Keep the current blur and let captures see the island: while recording, so
    /// the island is in the video, and with BRIM_GLASS_SHOT=1 for screenshots.
    fn glass_frozen(&self) -> bool {
        (self.recording.is_some() || glass_shot()) && self.backdrop_tex.is_some()
    }

    /// The lyric line to show in the resting pill, if lyrics are on and synced.
    fn pill_lyric(&self) -> Option<String> {
        if !self.store.settings.lyrics_in_pill {
            return None;
        }
        let m = self.media.lock().unwrap();
        if !m.playing {
            return None;
        }
        let l = self.lyrics.lock().unwrap();
        l.current(m.position_now())
            .map(|i| l.lines[i].1.clone())
            .filter(|t| t != "♪")
    }

    /// Ask for (or stop) the blurred screen copy, and take a new one when it's ready.
    fn sync_backdrop(&mut self, ctx: &egui::Context) {
        let s = &self.store.settings;
        let want = match s.surface.glass_tint() {
            Some(tint) if !s.hidden => {
                let ppp = ctx.pixels_per_point();
                Some(crate::backdrop::Request {
                    left: (self.origin.x * ppp).round() as i32,
                    top: (self.origin.y * ppp).round() as i32,
                    width: (WIN.x * ppp).round() as i32,
                    height: (WIN.y * ppp).round() as i32,
                    blur: s.glass_blur as f32 / 100.0 * 40.0 * ppp,
                    tint,
                })
            }
            _ => None,
        };
        *self.backdrop.want.lock().unwrap() = want;
        if want.is_none() {
            self.backdrop_tex = None;
            return;
        }
        let mut f = self.backdrop.frame.lock().unwrap();
        if let Some(frame) = f.as_mut()
            && self.backdrop_tex.as_ref().map(|t| t.0) != Some(frame.version)
            && !self.glass_frozen()
        {
            let img = std::mem::replace(
                &mut frame.image,
                egui::ColorImage::filled([1, 1], Color32::BLACK),
            );
            let tex = ctx.load_texture("backdrop", img, egui::TextureOptions::LINEAR);
            self.backdrop_tex = Some((frame.version, tex));
            self.backdrop_lum = frame.luminance;
        }
    }

    // ---------- resting views ----------

    fn rest_view(&mut self, ui: &mut Ui, rest: &Rest, r: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let upright = self.place() != Position::Top && r.height() > r.width();
        match rest {
            Rest::Slim => {}
            Rest::Agent => {
                // The one waiting for you first, else the longest working.
                let Some(a) = self
                    .agents
                    .iter()
                    .filter(|a| a.active())
                    .min_by_key(|a| (!a.needs_you, a.working))
                else {
                    return;
                };
                let (dot, what) = if a.needs_you {
                    (
                        theme::kind::ORANGE,
                        crate::i18n::tr("Needs you").to_string(),
                    )
                } else {
                    (
                        pal.accent,
                        crate::media::fmt_time(
                            a.working.map_or(0.0, |t| t.elapsed().as_secs_f64()),
                        ),
                    )
                };
                let pulse = if self.reduced() {
                    1.0
                } else {
                    0.6 + 0.4 * (self.motion_time(ui) as f32 * 3.0).sin().abs()
                };
                let name = if a.project.is_empty() {
                    a.agent.as_str()
                } else {
                    a.project.as_str()
                };
                if upright {
                    p.circle_filled(
                        Pos2::new(r.center().x, r.top() + 18.0),
                        4.5,
                        fade(dot, pulse),
                    );
                    ui::text(
                        &p,
                        Pos2::new(r.center().x, r.bottom() - 18.0),
                        Align2::CENTER_CENTER,
                        name,
                        theme::semibold(10.0),
                        pal.text,
                        r.width() - 8.0,
                    );
                } else {
                    p.circle_filled(
                        Pos2::new(r.left() + 18.0, r.center().y),
                        4.5,
                        fade(dot, pulse),
                    );
                    ui::text(
                        &p,
                        Pos2::new(r.left() + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        theme::semibold(11.5),
                        pal.text,
                        r.width() - 120.0,
                    );
                    p.text(
                        Pos2::new(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        what,
                        theme::mono(11.5),
                        if a.needs_you { dot } else { pal.text },
                    );
                }
                self.next_frame(ui.ctx());
            }
            Rest::Obs => {
                let o = self.obs.lock().unwrap().clone();
                // LIVE wins the label when both run; the dot pulses unless motion is reduced.
                let (label, d) = match (o.elapsed(o.streaming), o.elapsed(o.recording)) {
                    (Some(d), _) => ("LIVE", d),
                    (None, Some(d)) => ("REC", d),
                    _ => return,
                };
                let pulse = if self.reduced() {
                    1.0
                } else {
                    0.6 + 0.4 * (self.motion_time(ui) as f32 * 3.0).sin().abs()
                };
                let red = theme::kind::RED;
                let time = crate::media::fmt_time(d.as_secs_f64());
                if upright {
                    p.circle_filled(
                        Pos2::new(r.center().x, r.top() + 18.0),
                        4.5,
                        fade(red, pulse),
                    );
                    p.text(
                        Pos2::new(r.center().x, r.bottom() - 18.0),
                        Align2::CENTER_CENTER,
                        time,
                        theme::mono(10.0),
                        pal.text,
                    );
                } else {
                    p.circle_filled(
                        Pos2::new(r.left() + 18.0, r.center().y),
                        4.5,
                        fade(red, pulse),
                    );
                    p.text(
                        Pos2::new(r.left() + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        theme::bold(11.5),
                        red,
                    );
                    let lw = ui::text_width(&p, label, theme::bold(11.5));
                    ui::text(
                        &p,
                        Pos2::new(r.left() + 38.0 + lw, r.center().y),
                        Align2::LEFT_CENTER,
                        &o.scene,
                        theme::medium(11.0),
                        pal.dim,
                        r.width() - 110.0 - lw,
                    );
                    p.text(
                        Pos2::new(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        time,
                        theme::mono(11.5),
                        pal.text,
                    );
                }
                self.next_frame(ui.ctx());
            }
            Rest::Chat => {
                let Some(m) = self.newest_chat() else { return };
                // People's own colours, lifted when too dark to read on the pill.
                let name_color = m.color.map_or(pal.accent, |[r, g, b]| {
                    let c = Color32::from_rgb(r, g, b);
                    let light = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
                    if light < 110.0 {
                        theme::mix(c, Color32::WHITE, 0.45)
                    } else {
                        c
                    }
                });
                if upright {
                    ui::text(
                        &p,
                        Pos2::new(r.center().x, r.center().y),
                        Align2::CENTER_CENTER,
                        &m.name,
                        theme::semibold(10.0),
                        name_color,
                        r.width() - 8.0,
                    );
                } else {
                    let nw = ui::text_width(&p, &m.name, theme::semibold(11.5)).min(110.0);
                    ui::text(
                        &p,
                        Pos2::new(r.left() + 16.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &m.name,
                        theme::semibold(11.5),
                        name_color,
                        110.0,
                    );
                    ui::text(
                        &p,
                        Pos2::new(r.left() + 24.0 + nw, r.center().y),
                        Align2::LEFT_CENTER,
                        &m.text,
                        theme::sans(11.5),
                        pal.text,
                        r.width() - 40.0 - nw,
                    );
                }
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            Rest::Overlay => {
                let st = *self.stats.lock().unwrap();
                let pct =
                    |v: Option<f32>| v.map_or("–".to_string(), |v| format!("{:.0}%", v * 100.0));
                let now = crate::sys::local_time();
                // Shown in the order picked in Settings; the bar is the share used, if any.
                let parts: Vec<(&str, String, Option<f32>)> = self
                    .store
                    .settings
                    .overlay_show
                    .iter()
                    .filter_map(|k| match k.as_str() {
                        "fps" => Some((
                            "FPS",
                            crate::fps::foreground().map_or("–".to_string(), |f| f.to_string()),
                            None,
                        )),
                        "cpu" => Some(("CPU", pct(Some(st.cpu)), Some(st.cpu))),
                        "gpu" => Some(("GPU", pct(st.gpu), st.gpu)),
                        "ram" => Some(("RAM", pct(Some(st.ram)), Some(st.ram))),
                        "down" => Some(("↓", crate::stats::rate(st.down), None)),
                        "up" => Some(("↑", crate::stats::rate(st.up), None)),
                        "clock" => Some(("", crate::sys::clock_text(now.wHour, now.wMinute), None)),
                        _ => None,
                    })
                    .collect();
                if parts.is_empty() {
                    return;
                }
                // No background: a black edge keeps the text readable over a bright game.
                let bare = self.store.settings.overlay_bg == 2;
                // Label dim, value bright, spread evenly along the strip.
                let slot = (r.width() - 16.0) / parts.len() as f32;
                let (dim, bright) = if self.store.settings.overlay_bg == 0 {
                    (Color32::from_gray(150), Color32::WHITE)
                } else {
                    (pal.dim, pal.text)
                };
                for (i, (label, value, share)) in parts.iter().enumerate() {
                    let x = r.left() + 8.0 + slot * (i as f32 + 0.5);
                    let lw = if label.is_empty() {
                        0.0
                    } else {
                        ui::text_width(&p, label, theme::mono(9.5)) + 4.0
                    };
                    let vw = ui::text_width(&p, value, theme::mono(10.0));
                    let x0 = x - (lw + vw) / 2.0;
                    let y = r.center().y
                        - if self.store.settings.overlay_bars {
                            1.5
                        } else {
                            0.0
                        };
                    if bare {
                        for d in [
                            Vec2::new(1.0, 0.0),
                            Vec2::new(-1.0, 0.0),
                            Vec2::new(0.0, 1.0),
                            Vec2::new(0.0, -1.0),
                        ] {
                            p.text(
                                Pos2::new(x0, y) + d,
                                Align2::LEFT_CENTER,
                                *label,
                                theme::mono(9.5),
                                Color32::BLACK,
                            );
                            p.text(
                                Pos2::new(x0 + lw, y) + d,
                                Align2::LEFT_CENTER,
                                value,
                                theme::mono(10.0),
                                Color32::BLACK,
                            );
                        }
                    }
                    p.text(
                        Pos2::new(x0, y),
                        Align2::LEFT_CENTER,
                        *label,
                        theme::mono(9.5),
                        if bare { Color32::from_gray(200) } else { dim },
                    );
                    p.text(
                        Pos2::new(x0 + lw, y),
                        Align2::LEFT_CENTER,
                        value,
                        theme::mono(10.0),
                        if bare { Color32::WHITE } else { bright },
                    );
                    if self.store.settings.overlay_bars
                        && let Some(v) = share
                    {
                        let track = Rect::from_min_size(
                            Pos2::new(x0, r.bottom() - 4.0),
                            Vec2::new(lw + vw, 2.0),
                        );
                        p.rect_filled(track, 1.0, fade(bright, 0.18));
                        let used = Rect::from_min_size(
                            track.min,
                            Vec2::new(track.width() * v.clamp(0.0, 1.0), 2.0),
                        );
                        let c = if *v > 0.9 {
                            theme::kind::RED
                        } else if *v > 0.7 {
                            theme::kind::ORANGE
                        } else {
                            pal.accent
                        };
                        p.rect_filled(used, 1.0, c);
                    }
                }
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            Rest::Call => {
                let time = crate::media::fmt_time(
                    self.call_since.map_or(0.0, |t| t.elapsed().as_secs_f64()),
                );
                if upright {
                    icons::at(
                        &p,
                        Icon::Mic,
                        Pos2::new(r.center().x, r.top() + 20.0),
                        15.0,
                        theme::kind::ORANGE,
                    );
                    p.text(
                        Pos2::new(r.center().x, r.bottom() - 18.0),
                        Align2::CENTER_CENTER,
                        time,
                        theme::mono(10.0),
                        pal.text,
                    );
                } else {
                    icons::at(
                        &p,
                        Icon::Mic,
                        Pos2::new(r.left() + 20.0, r.center().y),
                        14.0,
                        theme::kind::ORANGE,
                    );
                    // The meeting clock: a calendar event going on now says how long is left.
                    let label = match self.meeting_left(ui.ctx()) {
                        Some(m) if m >= 60 => crate::i18n::trf(
                            "{}h {}m left",
                            &[&(m / 60), &(format!("{:02}", m % 60))],
                        ),
                        Some(m) => crate::i18n::trf("{} min left", &[&(m)]),
                        None => crate::i18n::tr("On a call").to_string(),
                    };
                    p.text(
                        Pos2::new(r.left() + 34.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        theme::semibold(11.5),
                        pal.text,
                    );
                    p.text(
                        Pos2::new(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        time,
                        theme::mono(11.5),
                        pal.text,
                    );
                }
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            Rest::Download => {
                let (name, bytes) = self
                    .watch
                    .download
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_default();
                let size = format!("{:.1} MB", bytes as f64 / 1_048_576.0);
                if upright {
                    icons::at(
                        &p,
                        Icon::Download,
                        Pos2::new(r.center().x, r.top() + 20.0),
                        15.0,
                        pal.accent,
                    );
                    p.text(
                        Pos2::new(r.center().x, r.bottom() - 18.0),
                        Align2::CENTER_CENTER,
                        format!("{:.0}M", bytes as f64 / 1_048_576.0),
                        theme::mono(10.0),
                        pal.text,
                    );
                } else {
                    icons::at(
                        &p,
                        Icon::Download,
                        Pos2::new(r.left() + 20.0, r.center().y),
                        14.0,
                        pal.accent,
                    );
                    let sw = ui::text_width(&p, &size, theme::mono(11.0));
                    ui::text(
                        &p,
                        Pos2::new(r.left() + 34.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        theme::semibold(11.5),
                        pal.text,
                        r.width() - 34.0 - sw - 28.0,
                    );
                    p.text(
                        Pos2::new(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        size,
                        theme::mono(11.0),
                        pal.dim,
                    );
                }
            }
            Rest::Pet(pet) => {
                // With motion reduced the pet stays sat in the middle.
                let t = if self.reduced() {
                    12.0
                } else {
                    ui.input(|i| i.time)
                };
                crate::pet::draw(&p, *pet, r, t, !upright, pal.text, pal.body);
                ui.ctx().request_repaint_after(Duration::from_millis(80));
            }
            Rest::Music => {
                let art = if upright {
                    Rect::from_min_size(
                        Pos2::new(r.center().x - 12.0, r.top() + 6.0),
                        Vec2::splat(24.0),
                    )
                } else {
                    Rect::from_min_size(
                        Pos2::new(r.left() + 12.0, r.top() + 6.0),
                        Vec2::splat(24.0),
                    )
                };
                match &self.art {
                    Some(tex) => ui::image_fill(ui, tex, art, 6.0, Color32::WHITE),
                    // No cover: a plain tile a shade lighter than the pill, as on the reference.
                    None => {
                        p.rect_filled(art, 6.0, mix(pal.body, Color32::WHITE, 0.12));
                    }
                }
                let vis = if upright {
                    Rect::from_center_size(
                        Pos2::new(r.center().x, r.bottom() - 16.0),
                        Vec2::new(18.0, 13.0),
                    )
                } else {
                    // Measured on the reference: 12.25 px in from the right, its
                    // bottom 7.75 px below the pill's middle.
                    Rect::from_min_size(
                        Pos2::new(r.right() - 12.25 - 19.5, r.center().y - 5.25),
                        Vec2::new(19.5, 13.0),
                    )
                };
                let m = self.media.lock().unwrap().clone();
                let line = if upright { None } else { self.pill_lyric() };
                if line.is_some() || (self.store.settings.title_in_pill && !upright) {
                    let left = art.right() + 8.0;
                    let text = line.unwrap_or_else(|| m.title.clone());
                    ui::text(
                        &p,
                        Pos2::new(left, r.center().y),
                        Align2::LEFT_CENTER,
                        &text,
                        theme::medium(12.0),
                        pal.text,
                        vis.left() - left - 8.0,
                    );
                }
                self.visualizer(ui, vis, m.playing, pal);
            }
            Rest::Recording => {
                let rec = self
                    .recording
                    .as_ref()
                    .map_or(0.0, |r| r.started.elapsed().as_secs_f64());
                let pulse = if self.reduced() {
                    1.0
                } else {
                    (ui.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5
                };
                let red = fade(theme::kind::RED, 0.55 + pulse * 0.45);
                let time = crate::media::fmt_time(rec);
                if upright {
                    p.circle_filled(Pos2::new(r.center().x, r.top() + 18.0), 5.0, red);
                    p.text(
                        Pos2::new(r.center().x, r.bottom() - 18.0),
                        Align2::CENTER_CENTER,
                        time,
                        theme::mono(10.0),
                        pal.text,
                    );
                } else {
                    p.circle_filled(Pos2::new(r.left() + 18.0, r.center().y), 5.0, red);
                    p.text(
                        Pos2::new(r.left() + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        "REC",
                        theme::semibold(11.5),
                        pal.text,
                    );
                    p.text(
                        Pos2::new(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        time,
                        theme::mono(11.5),
                        pal.text,
                    );
                }
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            Rest::Timer => {
                let left = self.focus.left().as_secs();
                let time = format!("{}:{:02}", left / 60, left % 60);
                let col = if self.focus.phase == FocusPhase::Break {
                    theme::kind::GREEN
                } else {
                    pal.accent
                };
                if upright {
                    icons::at(
                        &p,
                        Icon::Timer,
                        Pos2::new(r.center().x, r.top() + 18.0),
                        15.0,
                        col,
                    );
                    p.text(
                        Pos2::new(r.center().x, r.bottom() - 18.0),
                        Align2::CENTER_CENTER,
                        time,
                        theme::mono(10.0),
                        pal.text,
                    );
                } else {
                    icons::at(
                        &p,
                        Icon::Timer,
                        Pos2::new(r.left() + 20.0, r.center().y),
                        15.0,
                        col,
                    );
                    let label = if self.focus.phase == FocusPhase::Break {
                        crate::i18n::tr("Break")
                    } else {
                        crate::i18n::tr("Focus")
                    };
                    p.text(
                        Pos2::new(r.left() + 34.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        theme::semibold(11.5),
                        pal.text,
                    );
                    p.text(
                        Pos2::new(r.right() - 16.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        time,
                        theme::mono(11.5),
                        pal.text,
                    );
                }
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            Rest::Hud(h) => self.hud_view(&p, h, r, pal),
            Rest::Pop => {
                let Some((item, _)) = self.pop.clone() else {
                    return;
                };
                let icon = Rect::from_min_size(
                    Pos2::new(r.left() + 12.0, r.center().y - 16.0),
                    Vec2::splat(32.0),
                );
                self.log_icon(ui, &item, icon, pal);
                let x = icon.right() + 10.0;
                let mut w = r.right() - 18.0 - x;
                if item.app == crate::NIGHT_LIGHT_APP {
                    w -= 74.0;
                    let off = Rect::from_min_size(
                        Pos2::new(r.right() - 74.0, r.center().y - 11.0),
                        Vec2::new(62.0, 22.0),
                    );
                    if ui::chip(ui, off, "Turn off", true, pal).clicked() {
                        self.hw.state.lock().unwrap().night_light = Some(false);
                        self.hw.send(crate::hw::HwCmd::NightLight(false));
                        self.pop = None;
                    }
                } else if self.reminder_pop() {
                    w -= 118.0;
                    let snooze = Rect::from_min_size(
                        Pos2::new(r.right() - 126.0, r.center().y - 11.0),
                        Vec2::new(62.0, 22.0),
                    );
                    let done = Rect::from_min_size(
                        Pos2::new(r.right() - 58.0, r.center().y - 11.0),
                        Vec2::new(46.0, 22.0),
                    );
                    if ui::chip(ui, snooze, "Snooze", false, pal)
                        .on_hover_text(crate::i18n::tr("Remind me again in 10 minutes"))
                        .clicked()
                    {
                        let title = item.title.clone();
                        let now = crate::store::now_secs();
                        self.store.reminders.push(crate::store::Reminder {
                            title,
                            due: now + 600,
                            set_at: now,
                        });
                        self.store.reminders.sort_by_key(|r| r.due);
                        self.store.save();
                        self.pop = None;
                    }
                    if ui::chip(ui, done, "Done", true, pal).clicked() {
                        self.pop = None;
                    }
                }
                ui::text(
                    &p,
                    Pos2::new(x, r.top() + 12.0),
                    Align2::LEFT_TOP,
                    &item.app,
                    theme::medium(10.5),
                    pal.dim,
                    w,
                );
                ui::text(
                    &p,
                    Pos2::new(x, r.top() + 24.0),
                    Align2::LEFT_TOP,
                    &item.title,
                    theme::semibold(12.5),
                    pal.text,
                    w,
                );
                if !item.body.is_empty() {
                    let body = item.body.replace('\n', " ");
                    let tw = ui::text_width(&p, &item.title, theme::semibold(12.5)).min(w);
                    ui::text(
                        &p,
                        Pos2::new(x + tw + 6.0, r.top() + 24.0),
                        Align2::LEFT_TOP,
                        &body,
                        theme::sans(12.0),
                        pal.dim,
                        w - tw - 6.0,
                    );
                }
            }
        }
    }

    fn hud_view(&self, p: &egui::Painter, h: &Hud, r: Rect, pal: &Palette) {
        match h {
            Hud::Volume => {
                let a = self.audio.snapshot();
                let icon = if a.muted || a.volume < 0.005 {
                    Icon::VolumeOff
                } else {
                    Icon::Volume
                };
                icons::at(
                    p,
                    icon,
                    Pos2::new(r.left() + 20.0, r.center().y),
                    15.0,
                    pal.text,
                );
                let bar = Rect::from_min_max(
                    Pos2::new(r.left() + 38.0, r.center().y - 2.0),
                    Pos2::new(r.right() - 50.0, r.center().y + 2.0),
                );
                p.rect_filled(bar, 2.0, pal.chip);
                let v = if a.muted { 0.0 } else { a.volume };
                p.rect_filled(
                    Rect::from_min_max(
                        bar.min,
                        Pos2::new(bar.left() + bar.width() * v, bar.bottom()),
                    ),
                    2.0,
                    pal.accent,
                );
                p.text(
                    Pos2::new(r.right() - 16.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}", v * 100.0),
                    theme::mono(11.5),
                    pal.text,
                );
            }
            Hud::Lock(name, on) => {
                icons::at(
                    p,
                    Icon::Keyboard,
                    Pos2::new(r.left() + 20.0, r.center().y),
                    15.0,
                    pal.text,
                );
                p.text(
                    Pos2::new(r.left() + 36.0, r.center().y),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr(name),
                    theme::semibold(12.0),
                    pal.text,
                );
                let (label, col) = if *on {
                    (crate::i18n::tr("ON"), pal.accent)
                } else {
                    (crate::i18n::tr("OFF"), pal.dim)
                };
                p.text(
                    Pos2::new(r.right() - 16.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    label,
                    theme::mono(11.0),
                    col,
                );
            }
            Hud::Brightness => {
                let v = self
                    .watch
                    .brightness
                    .load(Ordering::Relaxed)
                    .saturating_sub(1) as f32
                    / 100.0;
                icons::at(
                    p,
                    Icon::Sun,
                    Pos2::new(r.left() + 20.0, r.center().y),
                    15.0,
                    pal.text,
                );
                let bar = Rect::from_min_max(
                    Pos2::new(r.left() + 38.0, r.center().y - 2.0),
                    Pos2::new(r.right() - 50.0, r.center().y + 2.0),
                );
                p.rect_filled(bar, 2.0, pal.chip);
                p.rect_filled(
                    Rect::from_min_max(
                        bar.min,
                        Pos2::new(bar.left() + bar.width() * v, bar.bottom()),
                    ),
                    2.0,
                    pal.accent,
                );
                p.text(
                    Pos2::new(r.right() - 16.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}", v * 100.0),
                    theme::mono(11.5),
                    pal.text,
                );
            }
            Hud::Battery(pct, charging) => {
                let col = if *charging {
                    theme::kind::GREEN
                } else if *pct <= 10 {
                    theme::kind::RED
                } else {
                    pal.text
                };
                icons::at(
                    p,
                    Icon::Battery,
                    Pos2::new(r.left() + 20.0, r.center().y),
                    15.0,
                    col,
                );
                let label = if *charging {
                    crate::i18n::tr("Charging")
                } else if *pct <= 20 {
                    crate::i18n::tr("Battery low")
                } else {
                    crate::i18n::tr("On battery")
                };
                p.text(
                    Pos2::new(r.left() + 36.0, r.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    theme::semibold(12.0),
                    pal.text,
                );
                p.text(
                    Pos2::new(r.right() - 16.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{pct}%"),
                    theme::mono(11.5),
                    col,
                );
            }
            Hud::Message(icon, text) => {
                icons::at(
                    p,
                    *icon,
                    Pos2::new(r.left() + 20.0, r.center().y),
                    15.0,
                    pal.accent,
                );
                ui::text(
                    p,
                    Pos2::new(r.left() + 36.0, r.center().y),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr(text),
                    theme::semibold(12.0),
                    pal.text,
                    r.width() - 52.0,
                );
            }
        }
    }

    /// The pill's visualizer: four columns of pixels (or bars), driven by what
    /// the PC is playing, or a gentle made-up rhythm when that can't be heard.
    pub(crate) fn visualizer(&self, ui: &Ui, rect: Rect, playing: bool, pal: &Palette) {
        let p = ui.painter();
        let t = self.motion_time(ui) as f32;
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
        // Columns 5.5 px apart, rows 4.5 px apart, 3 px squares (the reference's).
        for i in 0..4 {
            let x = rect.left() + i as f32 * 5.5;
            match self.store.settings.visualizer {
                Visualizer::Pixels => {
                    // Two or three squares while playing, one when paused.
                    let n = if playing {
                        (1.0 + level(i) * 2.0).round().clamp(2.0, 3.0) as usize
                    } else {
                        1
                    };
                    for k in 0..n {
                        let y = rect.bottom() - 3.0 - k as f32 * 4.5;
                        p.rect_filled(
                            Rect::from_min_size(Pos2::new(x, y), Vec2::splat(3.0)),
                            0.5,
                            pal.accent,
                        );
                    }
                }
                Visualizer::Bars => {
                    let h = 3.0 + level(i) * (rect.height() - 3.0);
                    p.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x, rect.bottom() - h),
                            Pos2::new(x + 3.0, rect.bottom()),
                        ),
                        1.5,
                        pal.accent,
                    );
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
            Tab::Web => self.web_tab(ui, card, pal),
            Tab::Notifications => self.notes_tab(ui, card, pal),
            Tab::Files => self.files_tab(ui, card, pal),
            Tab::Clipboard => self.clips_tab(ui, card, pal),
            Tab::Widgets => self.widgets_tab(ui, card, pal),
            Tab::Controls => self.controls_tab(ui, card, pal),
            Tab::Launcher => self.launcher_tab(ui, card, pal),
            Tab::Deck => self.deck_tab(ui, card, pal),
            Tab::Call => self.call_tab(ui, card, pal),
        }
    }

    /// Icons 22 px apart, centred on the card, a divider, then the gear.
    fn tab_row(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let tabs: Vec<Tab> = Tab::ALL
            .into_iter()
            .filter(|t| self.store.settings.panel_on(*t))
            .collect();
        let y = card.top() + theme::TAB_ROW_Y;
        let n = tabs.len() as f32;
        let width = (n - 1.0).max(0.0) * theme::TAB_STEP + 33.0;
        let start = card.center().x - width / 2.0;
        let p = ui.painter().clone();
        for (i, tab) in tabs.iter().enumerate() {
            let c = Pos2::new(start + i as f32 * theme::TAB_STEP, y);
            let r = ui::hit(
                ui,
                Rect::from_center_size(c, Vec2::new(20.0, 22.0)),
                ("tab", i),
            );
            let on = *tab == self.tab;
            let col = if on {
                pal.icon_on
            } else if r.hovered() {
                mix(pal.icon_off, pal.icon_on, 0.6)
            } else {
                pal.icon_off
            };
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
        p.line_segment(
            [Pos2::new(div, y - 6.0), Pos2::new(div, y + 6.0)],
            Stroke::new(1.0, pal.divider.gamma_multiply(1.6)),
        );
        let gear = Pos2::new(last + 33.0, y);
        let r = ui::hit(
            ui,
            Rect::from_center_size(gear, Vec2::new(20.0, 22.0)),
            "gear",
        );
        icons::at(
            &p,
            Icon::Gear,
            gear,
            13.0,
            if r.hovered() {
                pal.icon_on
            } else {
                pal.icon_off
            },
        );
        if r.clicked() {
            self.settings_open = true;
            ui.ctx().send_viewport_cmd_to(
                crate::settings_win::viewport_id(),
                egui::ViewportCommand::Focus,
            );
        }
    }
}

pub fn tab_icon(t: Tab) -> Icon {
    match t {
        Tab::Music => Icon::Music,
        Tab::Web => Icon::Globe,
        Tab::Notifications => Icon::Bell,
        Tab::Files => Icon::Folder,
        Tab::Clipboard => Icon::Clipboard,
        Tab::Widgets => Icon::Grid,
        Tab::Controls => Icon::Sliders,
        Tab::Launcher => Icon::Apps,
        Tab::Deck => Icon::Phone,
        Tab::Call => Icon::Headphones,
    }
}

fn glass_shot() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BRIM_GLASS_SHOT").is_some())
}
