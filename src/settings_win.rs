//! The settings window: a header with Brim's logo, a search box, a list of
//! pages on the left, and rows of title, description and a control on the
//! right. It uses the island's own surface and accent.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportId};

use crate::icons::{self, Icon};
use crate::store::{ClipLayout, MusicBackground, OpenOn, Position, Progress, Tab, Visualizer};
use crate::theme::{self, Accent, Palette, Surface, fade, mix};
use crate::weather::WeatherCmd;
use crate::{Brim, install_fonts, island, store, sys, tray, ui};

const SIZE: Vec2 = Vec2::new(800.0, 740.0);
const COL_X: f32 = 252.0;
const COL_W: f32 = 512.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    General,
    Appearance,
    Island,
    Panels,
    Widgets,
    Keys,
    About,
}

impl Page {
    const ALL: [Page; 7] = [Page::General, Page::Appearance, Page::Island, Page::Panels, Page::Widgets, Page::Keys, Page::About];
    fn label(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Island => "Island",
            Page::Panels => "Panels",
            Page::Widgets => "Widgets",
            Page::Keys => "Keys",
            Page::About => "About",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Page::General => Icon::Sliders,
            Page::Appearance => Icon::Palette,
            Page::Island => Icon::Island,
            Page::Panels => Icon::Grid,
            Page::Widgets => Icon::Gauge,
            Page::Keys => Icon::Keyboard,
            Page::About => Icon::Info,
        }
    }
}

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("brim-settings")
}

/// Lays out one settings row at a time inside the scrolling column, skipping
/// rows that don't match the search.
struct Rows<'a> {
    query: String,
    pal: &'a Palette,
}

impl Rows<'_> {
    fn matches(&self, a: &str, b: &str) -> bool {
        self.query.is_empty() || a.to_lowercase().contains(&self.query) || b.to_lowercase().contains(&self.query)
    }

    /// A section caption with a rule under it (hidden while searching).
    fn section(&self, ui: &mut Ui, name: &str) {
        if !self.query.is_empty() {
            return;
        }
        ui.add_space(22.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 22.0), Sense::hover());
        let p = ui.painter();
        p.text(r.left_top() + Vec2::new(0.0, 4.0), Align2::LEFT_TOP, name.to_uppercase(), theme::mono(10.5), self.pal.dim);
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, self.pal.divider));
    }

    /// A row: title, description, and a `w`×`h` control rect on the right (returned).
    fn row(&self, ui: &mut Ui, title: &str, desc: &str, w: f32, h: f32) -> Option<Rect> {
        if !self.matches(title, desc) {
            return None;
        }
        let p = ui.painter().clone();
        let text_w = COL_W - w - 36.0;
        let g = ui::para(&p, desc, theme::sans(12.5), self.pal.dim, text_w.max(200.0), 6);
        let height = (44.0 + g.size().y).max(h + 28.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, height), Sense::hover());
        p.text(r.left_top() + Vec2::new(0.0, 14.0), Align2::LEFT_TOP, title, theme::semibold(14.5), self.pal.text);
        p.galley(r.left_top() + Vec2::new(0.0, 36.0), g, self.pal.dim);
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, self.pal.divider));
        Some(Rect::from_min_size(Pos2::new(r.right() - w, r.center().y - h / 2.0), Vec2::new(w, h)))
    }
}

impl Brim {
    pub(crate) fn settings_window(&mut self, ctx: &egui::Context) {
        let builder = ViewportBuilder::default()
            .with_title("Brim settings")
            .with_inner_size(SIZE)
            .with_min_inner_size(SIZE)
            .with_resizable(false)
            .with_decorations(false)
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: crate::logo::logo_rgba(64), width: 64, height: 64 }))
            .with_taskbar(true);
        ctx.show_viewport_immediate(viewport_id(), builder, |ui, _| {
            if ui.input(|i| i.viewport().close_requested()) {
                self.settings_open = false;
                return;
            }
            self.settings_ui(ui);
        });
    }

    fn settings_ui(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        let pal = self.pal();
        let full = Rect::from_min_size(Pos2::ZERO, SIZE);
        let p = root.painter().clone();
        p.rect_filled(full, 0.0, pal.body);
        p.rect_stroke(full, 0.0, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
        if let Some(h) = sys::own_window_titled("Brim settings") {
            sys::round_corners(h);
        }

        // Header: drag to move, logo, name, version, close.
        let header = Rect::from_min_size(Pos2::ZERO, Vec2::new(SIZE.x - 56.0, 54.0));
        let drag = root.interact(header, root.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let logo = logo_texture(&ctx);
        egui::Image::new((logo.id(), Vec2::splat(26.0))).paint_at(root, Rect::from_min_size(Pos2::new(22.0, 14.0), Vec2::splat(26.0)));
        p.text(Pos2::new(58.0, 27.0), Align2::LEFT_CENTER, "Brim", theme::semibold(15.5), pal.icon_on);
        let nw = ui::text_width(&p, "Brim", theme::semibold(15.5));
        p.text(Pos2::new(66.0 + nw, 28.0), Align2::LEFT_CENTER, env!("CARGO_PKG_VERSION"), theme::mono(11.0), pal.dim);
        if ui::icon_button(root, Pos2::new(770.0, 27.0), 32.0, Icon::X, 13.0, pal.text, None, pal.tile).clicked() {
            self.settings_open = false;
        }

        // Search.
        let sb = Rect::from_min_max(Pos2::new(12.0, 60.0), Pos2::new(203.0, 94.0));
        p.rect_filled(sb, 17.0, mix(pal.body, Color32::BLACK, 0.15));
        p.rect_stroke(sb, 17.0, Stroke::new(1.0, mix(pal.rim, pal.body, 0.3)), StrokeKind::Inside);
        icons::at(&p, Icon::Search, Pos2::new(33.0, 77.0), 13.0, pal.dim);
        let mut child = root.new_child(UiBuilder::new().max_rect(Rect::from_min_max(Pos2::new(46.0, 67.0), Pos2::new(196.0, 88.0))));
        child.add(
            egui::TextEdit::singleline(&mut self.settings_query)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("Search settings").color(pal.dim))
                .text_color(pal.text)
                .font(theme::sans(13.0))
                .desired_width(150.0),
        );

        // Pages.
        for (i, page) in Page::ALL.iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(12.0, 104.0 + i as f32 * 38.0), Vec2::new(191.0, 36.0));
            let h = ui::hit(root, r, ("page", i));
            let on = self.settings_page == *page && self.settings_query.is_empty();
            if on {
                p.rect_filled(r, 8.0, pal.tile);
                p.rect_filled(Rect::from_center_size(Pos2::new(187.0, r.center().y), Vec2::splat(5.0)), 1.0, pal.accent);
            } else if h.hovered() {
                p.rect_filled(r, 8.0, fade(pal.tile, 0.6));
            }
            icons::at(&p, page.icon(), Pos2::new(33.0, r.center().y), 15.0, if on { pal.icon_on } else { pal.text });
            p.text(Pos2::new(52.0, r.center().y), Align2::LEFT_CENTER, page.label(), theme::medium(13.5), if on { pal.icon_on } else { pal.text });
            if h.clicked() {
                self.settings_page = *page;
                self.settings_query.clear();
            }
        }
        p.line_segment([Pos2::new(215.5, 54.0), Pos2::new(215.5, SIZE.y)], Stroke::new(1.0, pal.divider));

        // Content.
        let area = Rect::from_min_max(Pos2::new(216.0, 54.0), Pos2::new(SIZE.x - 1.0, SIZE.y - 1.0));
        let mut content = root.new_child(UiBuilder::new().max_rect(area));
        content.set_clip_rect(area);
        let rows = Rows { query: self.settings_query.trim().to_lowercase(), pal: &pal };
        egui::ScrollArea::vertical().id_salt(("settings", self.settings_page as u8, rows.query.is_empty())).auto_shrink(false).show(&mut content, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                ui.add_space(COL_X - area.left());
                ui.vertical(|ui| {
                    ui.set_width(COL_W);
                    ui.add_space(12.0);
                    if rows.query.is_empty() {
                        if self.settings_page == Page::Appearance {
                            self.preview(ui, &pal);
                        }
                        ui.add_space(18.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 56.0), Sense::hover());
                        let p = ui.painter();
                        p.text(r.left_top(), Align2::LEFT_TOP, "SETTINGS", theme::mono(10.5), pal.dim);
                        p.text(r.left_top() + Vec2::new(0.0, 14.0), Align2::LEFT_TOP, self.settings_page.label(), theme::bold(30.0), pal.icon_on);
                        self.page(ui, self.settings_page, &rows);
                    } else {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 40.0), Sense::hover());
                        ui.painter().text(r.left_top() + Vec2::new(0.0, 6.0), Align2::LEFT_TOP, "Results", theme::bold(24.0), pal.icon_on);
                        for page in Page::ALL {
                            self.page(ui, page, &rows);
                        }
                    }
                    ui.add_space(40.0);
                });
            });
        });
    }

    fn page(&mut self, ui: &mut Ui, page: Page, rows: &Rows) {
        let pal = *rows.pal;
        let ctx = ui.ctx().clone();
        let mut changed = false;
        match page {
            Page::General => {
                rows.section(ui, "Startup");
                if let Some(r) = rows.row(ui, "Start with Windows", "Brim starts when you sign in, sitting quietly at the edge of the screen.", 46.0, 26.0)
                    && ui::switch(ui, r, &mut self.autostart, "autostart", &pal)
                {
                    sys::set_autostart(self.autostart);
                }
                rows.section(ui, "Opening");
                if let Some(r) = rows.row(ui, "Open on", "Last tab reopens the card where you left it. Music always opens on the music card, or on the widgets while nothing plays.", 200.0, 30.0) {
                    let sel = if self.store.settings.open_on == OpenOn::Last { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Last tab", "Music"], Some(sel), "open-on", &pal) {
                        self.store.settings.open_on = if i == 0 { OpenOn::Last } else { OpenOn::Music };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Hover delay", "How long the pointer rests on the island before it opens.", 230.0, 26.0) {
                    let v = self.store.settings.hover_delay_ms as f32;
                    changed |= slider_value(ui, r, v, 50.0, 600.0, "hover", &pal, |v| format!("{:.0} ms", v)).map(|v| self.store.settings.hover_delay_ms = (v / 10.0).round() as u32 * 10).is_some();
                }
                if let Some(r) = rows.row(ui, "Slim strip under full windows", "When a maximized window covers the screen, the island shrinks to a thin line so it never hides tabs or toolbars.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.slim_when_covered, "slim", &pal);
                }
                rows.section(ui, "Data");
                if let Some(r) = rows.row(ui, "Clipboard history", "Remove every clip that isn't pinned.", 90.0, 30.0)
                    && ui::button(ui, r, "clear-hist", None, "Clear", pal.tile, pal.tile_hover, pal.text, theme::semibold(12.0), 15.0).clicked()
                {
                    self.store.clear_clips();
                    changed = true;
                }
                if let Some(r) = rows.row(ui, "Data folder", "Settings, clipboard pictures and the island's log live here.", 90.0, 30.0)
                    && ui::button(ui, r, "data", None, "Open", pal.tile, pal.tile_hover, pal.text, theme::semibold(12.0), 15.0).clicked()
                {
                    let _ = std::fs::create_dir_all(store::data_dir());
                    sys::open(&store::data_dir().display().to_string());
                }
            }
            Page::Appearance => {
                rows.section(ui, "Appearance");
                if let Some(r) = rows.row(ui, "Surface", "The colour of the island and this window.", 300.0, 58.0) {
                    for (i, s) in Surface::ALL.iter().enumerate() {
                        let cell = Rect::from_min_size(r.min + Vec2::new(i as f32 * 76.0, 0.0), Vec2::new(68.0, 58.0));
                        if surface_swatch(ui, cell, *s, self.store.settings.surface == *s, &pal) {
                            self.store.settings.surface = *s;
                            changed = true;
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "Accent", "The dot under the open tab, the visualizer, progress and highlights.", 200.0, 26.0) {
                    for (i, a) in Accent::ALL.iter().enumerate() {
                        let c = r.left_center() + Vec2::new(13.0 + i as f32 * 34.0, 0.0);
                        let h = ui::hit(ui, Rect::from_center_size(c, Vec2::splat(26.0)), ("accent", i));
                        let p = ui.painter();
                        p.circle_filled(c, 10.0, a.color());
                        if self.store.settings.accent == *a {
                            p.circle_stroke(c, 13.0, Stroke::new(2.0, pal.icon_on));
                        } else if h.hovered() {
                            p.circle_stroke(c, 13.0, Stroke::new(1.0, pal.dim));
                        }
                        if h.on_hover_text(a.label()).clicked() {
                            self.store.settings.accent = *a;
                            changed = true;
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "Font", if self.geist || !self.store.settings.geist { "System uses Segoe UI and Cascadia Mono. Geist is used when its font files are in the fonts folder." } else { "Geist isn't installed for Brim: put Geist-Regular, -Medium, -SemiBold, -Bold and GeistMono-Regular (.ttf or .otf) in %APPDATA%\\Brim\\fonts." }, 200.0, 30.0) {
                    let sel = if self.store.settings.geist { 1 } else { 0 };
                    if let Some(i) = ui::segmented(ui, r, &["System", "Geist"], Some(sel), "font", &pal) {
                        self.store.settings.geist = i == 1;
                        self.geist = install_fonts(&ctx, self.store.settings.geist);
                        changed = true;
                    }
                }
                rows.section(ui, "Music");
                if let Some(r) = rows.row(ui, "Visualizer", "What moves on the resting pill while music plays.", 200.0, 30.0) {
                    let sel = if self.store.settings.visualizer == Visualizer::Pixels { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Pixels", "Bars"], Some(sel), "vis", &pal) {
                        self.store.settings.visualizer = if i == 0 { Visualizer::Pixels } else { Visualizer::Bars };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Progress bar", "Wave ripples while a song plays and lies flat when it's paused.", 200.0, 30.0) {
                    let sel = if self.store.settings.progress == Progress::Wave { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Wave", "Line"], Some(sel), "prog", &pal) {
                        self.store.settings.progress = if i == 0 { Progress::Wave } else { Progress::Line };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Music background", "Soft streaks of the cover's colours behind the music card, or the plain surface.", 200.0, 30.0) {
                    let sel = if self.store.settings.music_background == MusicBackground::Album { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Cover", "Plain"], Some(sel), "bg", &pal) {
                        self.store.settings.music_background = if i == 0 { MusicBackground::Album } else { MusicBackground::Plain };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Song title in the pill", "Show the song's name between the cover and the visualizer.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.title_in_pill, "title-pill", &pal);
                }
                rows.section(ui, "Motion");
                if let Some(r) = rows.row(ui, "Reduce motion", "The island opens and closes without bouncing.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.reduce_motion, "reduce", &pal);
                }
            }
            Page::Island => {
                rows.section(ui, "Place");
                if let Some(r) = rows.row(ui, "Position", "Top centre, or upright against the right side of the screen, where it opens sideways into the same card.", 200.0, 30.0) {
                    let sel = if self.store.settings.position == Position::Top { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Top", "Right side"], Some(sel), "pos", &pal) {
                        self.store.settings.position = if i == 0 { Position::Top } else { Position::Right };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Distance from the edge", "Space between the screen's edge and the island.", 230.0, 26.0) {
                    changed |= slider_value(ui, r, self.store.settings.edge_gap, 0.0, 24.0, "gap", &pal, |v| format!("{:.0} px", v)).map(|v| self.store.settings.edge_gap = v.round()).is_some();
                }
                rows.section(ui, "Pop-ups");
                if let Some(r) = rows.row(ui, "Notification pop-up", "New notifications and things Brim saves show on the closed island for a moment. Rest on it to open them.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.notification_pop, "pop", &pal);
                }
                if let Some(r) = rows.row(ui, "Pop-up time", "How long a pop-up stays.", 230.0, 26.0) {
                    changed |= slider_value(ui, r, self.store.settings.notification_seconds as f32, 2.0, 10.0, "pop-secs", &pal, |v| format!("{:.0} s", v)).map(|v| self.store.settings.notification_seconds = v.round() as u32).is_some();
                }
                if let Some(r) = rows.row(ui, "Volume", "Show the volume on the island when it changes.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.volume_hud, "vol-hud", &pal);
                }
                if let Some(r) = rows.row(ui, "Caps Lock and Num Lock", "Show when they turn on or off.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.lock_hud, "lock-hud", &pal);
                }
            }
            Page::Panels => {
                rows.section(ui, "Tabs");
                for tab in Tab::ALL {
                    let desc = match tab {
                        Tab::Music => "What's playing in any app, with controls.",
                        Tab::Notifications => "What the island has announced, newest first.",
                        Tab::Files => "A shelf for files, and Send to phone.",
                        Tab::Clipboard => "What you copied, ready to copy again.",
                        Tab::Widgets => "Today, a focus timer, weather and system stats.",
                        Tab::Controls => "Brightness, volume, radios and power mode.",
                        Tab::Launcher => "Screenshot, snip, record, and six favourites.",
                        Tab::Call => "Mic mute, devices and a camera mirror.",
                    };
                    if let Some(r) = rows.row(ui, tab.label(), desc, 46.0, 26.0) {
                        let mut on = self.store.settings.panel_on(tab);
                        if ui::switch(ui, r, &mut on, tab.label(), &pal) {
                            self.store.settings.set_panel(tab, on);
                            changed = true;
                        }
                    }
                }
                rows.section(ui, "Clipboard");
                if let Some(r) = rows.row(ui, "Keep", "How many clips to keep. Pinned clips don't count and never expire.", 230.0, 26.0) {
                    let v = self.store.settings.clip_limit as f32;
                    if let Some(v) = slider_value(ui, r, v, 3.0, 50.0, "clip-limit", &pal, |v| format!("{:.0}", v)) {
                        self.store.settings.clip_limit = v.round() as usize;
                        self.store.trim_clips(store::now_secs());
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Forget after", "Clips older than this are dropped.", 230.0, 26.0) {
                    let v = self.store.settings.clip_hours as f32;
                    if let Some(v) = slider_value(ui, r, v, 1.0, 48.0, "clip-hours", &pal, |v| format!("{:.0} h", v)) {
                        self.store.settings.clip_hours = v.round() as u32;
                        self.store.trim_clips(store::now_secs());
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Layout", "Cards in a row, or a compact list.", 200.0, 30.0) {
                    let sel = if self.store.settings.clip_layout == ClipLayout::Cards { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Cards", "List"], Some(sel), "clip-layout", &pal) {
                        self.store.settings.clip_layout = if i == 0 { ClipLayout::Cards } else { ClipLayout::List };
                        changed = true;
                    }
                }
                rows.section(ui, "Notifications");
                let status = self.notify.lock().unwrap().error.clone();
                let desc = status.unwrap_or_else(|| "Copy Windows notifications into the island and its Notifications tab.".into());
                if let Some(r) = rows.row(ui, "Mirror Windows notifications", &desc, 46.0, 26.0)
                    && ui::switch(ui, r, &mut self.store.settings.notifications, "notes", &pal)
                {
                    self.notify_on.store(self.store.settings.notifications, std::sync::atomic::Ordering::Relaxed);
                    changed = true;
                }
                rows.section(ui, "Recording and screenshots");
                if let Some(r) = rows.row(ui, "Record the microphone", "Your voice goes into screen recordings.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.record_mic, "rec-mic", &pal);
                }
                if let Some(r) = rows.row(ui, "Record PC sound", "What the PC plays goes into screen recordings too.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.record_pc_sound, "rec-pc", &pal);
                }
                if let Some(r) = rows.row(ui, "Recordings", "Saved as MP4 in Videos\\Brim.", 90.0, 30.0)
                    && ui::button(ui, r, "rec-folder", None, "Open", pal.tile, pal.tile_hover, pal.text, theme::semibold(12.0), 15.0).clicked()
                {
                    let d = crate::recorder::folder();
                    let _ = std::fs::create_dir_all(&d);
                    sys::open(&d.display().to_string());
                }
                if let Some(r) = rows.row(ui, "Screenshots", "Saved as PNG in Pictures\\Screenshots, and put on the shelf.", 90.0, 30.0)
                    && ui::button(ui, r, "shot-folder", None, "Open", pal.tile, pal.tile_hover, pal.text, theme::semibold(12.0), 15.0).clicked()
                {
                    let d = sys::pictures_dir().join("Screenshots");
                    let _ = std::fs::create_dir_all(&d);
                    sys::open(&d.display().to_string());
                }
            }
            Page::Widgets => {
                rows.section(ui, "Weather");
                let place = self.store.settings.weather_place.as_ref().map_or("No place yet".to_string(), |p| p.name.clone());
                if let Some(r) = rows.row(ui, "Place", &format!("{place}. Forecasts come from Open-Meteo; only the place leaves this PC."), 150.0, 30.0)
                    && ui::button(ui, r, "locate", Some(Icon::Globe), "Use my location", pal.tile, pal.tile_hover, pal.text, theme::semibold(12.0), 15.0).clicked()
                {
                    let _ = self.weather_tx.send(WeatherCmd::Locate);
                }
                if rows.matches("search for a city place", "") {
                    self.city_search(ui, &pal);
                }
                if let Some(r) = rows.row(ui, "Fahrenheit", "Show temperatures in °F instead of °C.", 46.0, 26.0)
                    && ui::switch(ui, r, &mut self.store.settings.fahrenheit, "fahrenheit", &pal)
                {
                    if let Some(p) = &self.store.settings.weather_place {
                        let _ = self.weather_tx.send(WeatherCmd::Refresh(p.clone(), self.store.settings.fahrenheit));
                    }
                    changed = true;
                }
                rows.section(ui, "Focus timer");
                if let Some(r) = rows.row(ui, "Focus length", "Minutes of work per round.", 230.0, 26.0) {
                    let v = self.store.settings.focus_minutes as f32;
                    if let Some(v) = slider_value(ui, r, v, 5.0, 90.0, "focus-len", &pal, |v| format!("{:.0} min", v)) {
                        self.store.settings.focus_minutes = v.round() as u32;
                        if self.focus.phase == crate::FocusPhase::Idle {
                            self.focus.total = Duration::from_secs(self.store.settings.focus_minutes as u64 * 60);
                        }
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Break length", "Minutes of rest after each round.", 230.0, 26.0) {
                    let v = self.store.settings.break_minutes as f32;
                    changed |= slider_value(ui, r, v, 1.0, 30.0, "break-len", &pal, |v| format!("{:.0} min", v)).map(|v| self.store.settings.break_minutes = v.round() as u32).is_some();
                }
            }
            Page::Keys => {
                rows.section(ui, "Shortcuts");
                let taken = self.tray.as_ref().map(|t| t.taken.clone()).unwrap_or_default();
                for (keys, what, _) in tray::KEYS {
                    let desc = if taken.contains(&keys) { "Another app already uses this shortcut." } else { "" };
                    if let Some(r) = rows.row(ui, what, desc, 230.0, 26.0) {
                        key_caps(ui, r, keys, &pal);
                    }
                }
            }
            Page::About => {
                if rows.query.is_empty() {
                    ui.add_space(20.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 84.0), Sense::hover());
                    let logo = logo_texture(&ctx);
                    egui::Image::new((logo.id(), Vec2::splat(64.0))).paint_at(ui, Rect::from_min_size(r.min + Vec2::new(0.0, 6.0), Vec2::splat(64.0)));
                    let p = ui.painter();
                    p.text(r.min + Vec2::new(82.0, 18.0), Align2::LEFT_TOP, "Brim", theme::bold(22.0), pal.icon_on);
                    p.text(r.min + Vec2::new(82.0, 48.0), Align2::LEFT_TOP, format!("Version {}", env!("CARGO_PKG_VERSION")), theme::mono(11.5), pal.dim);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 60.0), Sense::hover());
                    let g = ui::para(ui.painter(), "A hover island for the edge of a Windows screen: music, notifications, files, clipboard, widgets, quick controls, a launcher and call checks. Written in Rust.", theme::sans(12.5), pal.text, COL_W, 4);
                    ui.painter().galley(r.min, g, pal.text);
                }
                rows.section(ui, "Brim");
                if let Some(r) = rows.row(ui, "Quit Brim", "Close the island until you start Brim again.", 90.0, 30.0)
                    && ui::button(ui, r, "quit", None, "Quit", mix(pal.tile, theme::kind::RED, 0.3), mix(pal.tile, theme::kind::RED, 0.45), pal.icon_on, theme::semibold(12.0), 15.0).clicked()
                {
                    self.quit = true;
                }
            }
        }
        if changed {
            self.store.save();
        }
    }

    /// Search for a place by name, with results to pick from.
    fn city_search(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 34.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(r, 17.0, mix(pal.body, Color32::BLACK, 0.15));
        p.rect_stroke(r, 17.0, Stroke::new(1.0, mix(pal.rim, pal.body, 0.3)), StrokeKind::Inside);
        icons::at(&p, Icon::Search, r.left_center() + Vec2::new(18.0, 0.0), 13.0, pal.dim);
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(r.min + Vec2::new(34.0, 7.0), r.max - Vec2::new(12.0, 6.0))));
        let resp = child.add(
            egui::TextEdit::singleline(&mut self.city_query)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("Search for a city").color(pal.dim))
                .text_color(pal.text)
                .font(theme::sans(13.0))
                .desired_width(r.width() - 50.0),
        );
        if resp.changed() {
            self.city_typed_at = Some(Instant::now());
        }
        // Search once typing pauses, not on every key.
        if let Some(at) = self.city_typed_at {
            if at.elapsed() > Duration::from_millis(400) {
                self.city_typed_at = None;
                if self.city_query.trim().chars().count() >= 2 {
                    let _ = self.weather_tx.send(WeatherCmd::Search(self.city_query.trim().to_string()));
                }
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
        }
        let (results, busy, error) = {
            let w = self.weather.lock().unwrap();
            (w.search_results.clone(), w.busy, w.error.clone())
        };
        let mut picked = None;
        for (i, place) in results.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 30.0), Sense::hover());
            let h = ui::hit(ui, r, ("place", i));
            if h.hovered() {
                ui.painter().rect_filled(r, 8.0, pal.tile);
            }
            ui.painter().text(r.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, &place.name, theme::medium(13.0), pal.text);
            if h.clicked() {
                picked = Some(place.clone());
            }
        }
        if busy {
            let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 24.0), Sense::hover());
            ui.painter().text(r.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, "Searching…", theme::sans(12.0), pal.dim);
        } else if let Some(e) = error
            && !self.city_query.is_empty()
        {
            let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 24.0), Sense::hover());
            ui::text(ui.painter(), r.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, &e, theme::sans(12.0), theme::kind::RED, COL_W - 20.0);
        }
        if let Some(p) = picked {
            self.set_place(p);
        }
        ui.add_space(6.0);
    }

    /// A still picture of the island in the current surface and accent.
    fn preview(&mut self, ui: &mut Ui, pal: &Palette) {
        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 210.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(r, 12.0, mix(pal.accent, Color32::BLACK, 0.72));
        let t = ui.input(|i| i.time);
        let card = Rect::from_min_size(Pos2::new(r.right() - 412.0, r.top() + 12.0), Vec2::new(400.0, 166.0));
        p.rect_filled(card, theme::CARD_RADIUS, pal.body);
        p.rect_stroke(card, theme::CARD_RADIUS, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
        if pal.petals {
            ui::petals(&p, card, theme::CARD_RADIUS, t, pal.petal, 1.0);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        let tabs: Vec<Tab> = Tab::ALL.into_iter().filter(|x| self.store.settings.panel_on(*x)).collect();
        let n = tabs.len() as f32;
        let start = card.center().x - ((n - 1.0) * theme::TAB_STEP + 33.0) / 2.0;
        for (i, tab) in tabs.iter().enumerate() {
            let c = Pos2::new(start + i as f32 * theme::TAB_STEP, card.top() + theme::TAB_ROW_Y);
            icons::at(&p, island::tab_icon(*tab), c, 14.0, if i == 0 { pal.icon_on } else { pal.icon_off });
            if i == 0 {
                p.circle_filled(c + Vec2::new(0.0, 10.5), 1.5, pal.accent);
            }
        }
        let gear = Pos2::new(start + (n - 1.0) * theme::TAB_STEP + 33.0, card.top() + theme::TAB_ROW_Y);
        icons::at(&p, Icon::Gear, gear, 13.0, pal.icon_off);
        let art = Rect::from_min_size(card.min + Vec2::new(26.0, 36.0), Vec2::splat(64.0));
        p.rect_filled(art, 8.0, mix(pal.accent, Color32::BLACK, 0.35));
        icons::at(&p, Icon::Music, art.center(), 26.0, pal.accent);
        p.text(card.min + Vec2::new(111.0, 53.0), Align2::LEFT_CENTER, "Evening Static", theme::bold(15.0), pal.icon_on);
        p.text(card.min + Vec2::new(111.0, 74.0), Align2::LEFT_CENTER, "The Night Shifts", theme::medium(12.5), fade(pal.text, 0.8));
        icons::at(&p, Icon::Prev, card.min + Vec2::new(270.0, 67.0), 15.0, pal.icon_on);
        icons::at(&p, Icon::Pause, card.min + Vec2::new(317.0, 67.0), 22.0, pal.icon_on);
        icons::at(&p, Icon::Next, card.min + Vec2::new(363.0, 67.0), 15.0, pal.icon_on);
        let bar = Rect::from_min_max(card.min + Vec2::new(20.0, 117.0), card.min + Vec2::new(378.0, 131.0));
        let wavy = self.store.settings.progress == Progress::Wave;
        let _ = ui::progress(ui, bar, 0.32, 1.0, (t * 5.0) as f32, wavy, pal.accent, Color32::from_white_alpha(45));
        p.text(card.min + Vec2::new(21.0, 148.0), Align2::LEFT_CENTER, "1:05", theme::mono(11.5), pal.text);
        p.text(card.min + Vec2::new(378.0, 148.0), Align2::RIGHT_CENTER, "-2:28", theme::mono(11.5), pal.text);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        p.text(Pos2::new(r.left() + 14.0, r.bottom() - 16.0), Align2::LEFT_CENTER, "Preview. Changes apply to the island right away.", theme::sans(11.5), Color32::from_white_alpha(200));
    }
}

/// A slider with its value written to the right. Returns the new value while it moves.
#[allow(clippy::too_many_arguments)]
fn slider_value(ui: &Ui, r: Rect, v: f32, lo: f32, hi: f32, id: &str, pal: &Palette, fmt: impl Fn(f32) -> String) -> Option<f32> {
    let track = Rect::from_min_max(r.min + Vec2::new(8.0, 0.0), Pos2::new(r.right() - 64.0, r.bottom()));
    let out = ui::slider(ui, track, (v - lo) / (hi - lo), id, pal, pal.accent).map(|f| lo + f * (hi - lo));
    ui.painter().text(Pos2::new(r.right(), r.center().y), Align2::RIGHT_CENTER, fmt(out.unwrap_or(v)), theme::mono(12.0), pal.text);
    out
}

/// A surface choice: a little island in that surface, its name underneath.
fn surface_swatch(ui: &Ui, cell: Rect, s: Surface, on: bool, pal: &Palette) -> bool {
    let h = ui::hit(ui, cell, ("surface", s.label()));
    let sp = Palette::new(s, Accent::Pink);
    let p = ui.painter();
    let swatch = Rect::from_min_size(cell.min, Vec2::new(cell.width(), 38.0));
    p.rect_filled(swatch, 10.0, sp.body);
    p.rect_stroke(swatch, 10.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.accent } else if h.hovered() { pal.dim } else { sp.rim }), StrokeKind::Inside);
    p.rect_filled(Rect::from_center_size(swatch.center(), Vec2::new(30.0, 9.0)), 4.5, sp.icon_off);
    p.text(Pos2::new(cell.center().x, cell.bottom() - 7.0), Align2::CENTER_CENTER, s.label(), theme::medium(11.5), if on { pal.icon_on } else { pal.dim });
    h.clicked()
}

/// "Ctrl + Alt + N" drawn as key caps, right-aligned in `r`.
fn key_caps(ui: &Ui, r: Rect, keys: &str, pal: &Palette) {
    let p = ui.painter();
    let parts: Vec<&str> = keys.split(" + ").collect();
    let widths: Vec<f32> = parts.iter().map(|k| ui::text_width(p, k, theme::mono(11.5)) + 16.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + (parts.len() as f32 - 1.0) * 6.0;
    let mut x = r.right() - total;
    for (k, w) in parts.iter().zip(widths) {
        let cap = Rect::from_min_size(Pos2::new(x, r.center().y - 12.0), Vec2::new(w, 24.0));
        p.rect_filled(cap, 6.0, pal.tile);
        p.rect_stroke(cap, 6.0, Stroke::new(1.0, pal.divider), StrokeKind::Inside);
        p.text(cap.center(), Align2::CENTER_CENTER, *k, theme::mono(11.5), pal.text);
        x += w + 6.0;
    }
}

fn logo_texture(ctx: &egui::Context) -> TextureHandle {
    #[allow(deprecated)]
    let id = egui::Id::new("brim-logo-tex");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], &crate::logo::logo_rgba(128));
    let t = ctx.load_texture("brim-logo", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}
