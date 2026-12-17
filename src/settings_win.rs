//! The settings window: a header with Brim's logo, a search box, a list of
//! pages on the left, and rows of title, description and a control on the
//! right. It uses the island's own surface and accent.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder,
    Vec2, ViewportBuilder, ViewportId,
};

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
    Taskbar,
    Panels,
    Widgets,
    Keys,
    About,
}

impl Page {
    const ALL: [Page; 8] = [
        Page::General,
        Page::Appearance,
        Page::Island,
        Page::Taskbar,
        Page::Panels,
        Page::Widgets,
        Page::Keys,
        Page::About,
    ];
    pub fn named(name: &str) -> Option<Page> {
        Page::ALL
            .into_iter()
            .find(|p| p.label().eq_ignore_ascii_case(name))
    }
    fn label(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Island => "Island",
            Page::Taskbar => "Taskbar",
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
            Page::Taskbar => Icon::Apps,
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
        self.query.is_empty()
            || a.to_lowercase().contains(&self.query)
            || b.to_lowercase().contains(&self.query)
    }

    /// A section caption with a rule under it (hidden while searching).
    fn section(&self, ui: &mut Ui, name: &str) {
        let name = crate::i18n::tr(name);
        if !self.query.is_empty() {
            return;
        }
        ui.add_space(22.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 22.0), Sense::hover());
        let p = ui.painter();
        p.text(
            r.left_top() + Vec2::new(0.0, 4.0),
            Align2::LEFT_TOP,
            name.to_uppercase(),
            theme::mono(10.5),
            self.pal.dim,
        );
        p.line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1.0, self.pal.divider),
        );
    }

    /// A row: title, description, and a `w`×`h` control rect on the right (returned).
    fn row(&self, ui: &mut Ui, title: &str, desc: &str, w: f32, h: f32) -> Option<Rect> {
        let (title, desc) = (crate::i18n::tr(title), crate::i18n::tr(desc));
        if !self.matches(title, desc) {
            return None;
        }
        let p = ui.painter().clone();
        let text_w = COL_W - w - 36.0;
        let g = ui::para(
            &p,
            desc,
            theme::sans(12.5),
            self.pal.dim,
            text_w.max(200.0),
            6,
        );
        let height = (44.0 + g.size().y).max(h + 28.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, height), Sense::hover());
        p.text(
            r.left_top() + Vec2::new(0.0, 14.0),
            Align2::LEFT_TOP,
            title,
            theme::semibold(14.5),
            self.pal.text,
        );
        p.galley(r.left_top() + Vec2::new(0.0, 36.0), g, self.pal.dim);
        p.line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1.0, self.pal.divider),
        );
        Some(Rect::from_min_size(
            Pos2::new(r.right() - w, r.center().y - h / 2.0),
            Vec2::new(w, h),
        ))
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
            .with_icon(std::sync::Arc::new(egui::IconData {
                rgba: crate::logo::logo_rgba(64),
                width: 64,
                height: 64,
            }))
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
        let pal = self.window_pal();
        let full = Rect::from_min_size(Pos2::ZERO, SIZE);
        let p = root.painter().clone();
        p.rect_filled(full, 0.0, pal.body);
        p.rect_stroke(full, 0.0, Stroke::new(1.0, pal.rim), StrokeKind::Inside);
        if let Some(h) = sys::own_window_titled("Brim settings") {
            sys::round_corners(h);
        }

        // Header: drag to move, logo, name, version, close.
        let header = Rect::from_min_size(Pos2::ZERO, Vec2::new(SIZE.x - 56.0, 54.0));
        let drag = root.interact(
            header,
            root.scope_id().with("drag"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let logo = logo_texture(&ctx);
        egui::Image::new((logo.id(), Vec2::splat(26.0))).paint_at(
            root,
            Rect::from_min_size(Pos2::new(22.0, 14.0), Vec2::splat(26.0)),
        );
        p.text(
            Pos2::new(58.0, 27.0),
            Align2::LEFT_CENTER,
            "Brim",
            theme::semibold(15.5),
            pal.icon_on,
        );
        let nw = ui::text_width(&p, "Brim", theme::semibold(15.5));
        p.text(
            Pos2::new(66.0 + nw, 28.0),
            Align2::LEFT_CENTER,
            env!("CARGO_PKG_VERSION"),
            theme::mono(11.0),
            pal.dim,
        );
        if ui::icon_button(
            root,
            Pos2::new(770.0, 27.0),
            32.0,
            Icon::X,
            13.0,
            pal.text,
            None,
            pal.tile,
        )
        .clicked()
        {
            self.settings_open = false;
        }

        // Search.
        let sb = Rect::from_min_max(Pos2::new(12.0, 60.0), Pos2::new(203.0, 94.0));
        p.rect_filled(sb, 17.0, mix(pal.body, Color32::BLACK, 0.15));
        p.rect_stroke(
            sb,
            17.0,
            Stroke::new(1.0, mix(pal.rim, pal.body, 0.3)),
            StrokeKind::Inside,
        );
        icons::at(&p, Icon::Search, Pos2::new(33.0, 77.0), 13.0, pal.dim);
        let mut child = root.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
            Pos2::new(46.0, 67.0),
            Pos2::new(196.0, 88.0),
        )));
        child.add(
            egui::TextEdit::singleline(&mut self.settings_query)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(crate::i18n::tr("Search settings")).color(pal.dim))
                .text_color(pal.text)
                .font(theme::sans(13.0))
                .desired_width(150.0),
        );

        // Pages.
        for (i, page) in Page::ALL.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(12.0, 104.0 + i as f32 * 38.0),
                Vec2::new(191.0, 36.0),
            );
            let h = ui::hit(root, r, ("page", i));
            let on = self.settings_page == *page && self.settings_query.is_empty();
            if on {
                p.rect_filled(r, 8.0, pal.tile);
                p.rect_filled(
                    Rect::from_center_size(Pos2::new(187.0, r.center().y), Vec2::splat(5.0)),
                    1.0,
                    pal.accent,
                );
            } else if h.hovered() {
                p.rect_filled(r, 8.0, fade(pal.tile, 0.6));
            }
            icons::at(
                &p,
                page.icon(),
                Pos2::new(33.0, r.center().y),
                15.0,
                if on { pal.icon_on } else { pal.text },
            );
            p.text(
                Pos2::new(52.0, r.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::tr(page.label()),
                theme::medium(13.5),
                if on { pal.icon_on } else { pal.text },
            );
            if h.clicked() {
                self.settings_page = *page;
                self.settings_query.clear();
            }
        }
        p.line_segment(
            [Pos2::new(215.5, 54.0), Pos2::new(215.5, SIZE.y)],
            Stroke::new(1.0, pal.divider),
        );

        // Content.
        let area = Rect::from_min_max(
            Pos2::new(216.0, 54.0),
            Pos2::new(SIZE.x - 1.0, SIZE.y - 1.0),
        );
        let mut content = root.new_child(UiBuilder::new().max_rect(area));
        content.set_clip_rect(area);
        let rows = Rows {
            query: self.settings_query.trim().to_lowercase(),
            pal: &pal,
        };
        egui::ScrollArea::vertical()
            .id_salt(("settings", self.settings_page as u8, rows.query.is_empty()))
            .auto_shrink(false)
            .show(&mut content, |ui| {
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
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(COL_W, 56.0), Sense::hover());
                            let p = ui.painter();
                            p.text(
                                r.left_top(),
                                Align2::LEFT_TOP,
                                crate::i18n::tr("SETTINGS"),
                                theme::mono(10.5),
                                pal.dim,
                            );
                            p.text(
                                r.left_top() + Vec2::new(0.0, 14.0),
                                Align2::LEFT_TOP,
                                crate::i18n::tr(self.settings_page.label()),
                                theme::bold(30.0),
                                pal.icon_on,
                            );
                            self.page(ui, self.settings_page, &rows);
                        } else {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(COL_W, 40.0), Sense::hover());
                            ui.painter().text(
                                r.left_top() + Vec2::new(0.0, 6.0),
                                Align2::LEFT_TOP,
                                crate::i18n::tr("Results"),
                                theme::bold(24.0),
                                pal.icon_on,
                            );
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
                rows.section(ui, "Language");
                if let Some(r) = rows.row(ui, "Language", "The island, its pop-ups and this window. Changes straight away. Some text is still English while translations are added.", 200.0, 28.0) {
                    let cur = self.store.settings.language.clone();
                    let name = |c: &str| crate::i18n::LANGS.iter().find(|l| l.0 == c).map_or("", |l| l.1);
                    let shown = if cur.is_empty() {
                        crate::i18n::trf("Windows ({})", &[&(name(crate::i18n::windows_language()))])
                    } else {
                        name(&cur).to_string()
                    };
                    let mut pick = cur.clone();
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    egui::ComboBox::from_id_salt("language")
                        .selected_text(shown)
                        .width(r.width())
                        .show_ui(&mut child, |ui| {
                            ui.selectable_value(&mut pick, String::new(), crate::i18n::tr("Same as Windows"));
                            for (code, native) in crate::i18n::LANGS {
                                ui.selectable_value(&mut pick, code.to_string(), native);
                            }
                        });
                    if pick != cur {
                        crate::i18n::set(&pick);
                        self.store.settings.language = pick;
                        changed = true;
                    }
                }
                rows.section(ui, "Startup");
                if let Some(r) = rows.row(
                    ui,
                    "Start with Windows",
                    "Brim starts when you sign in, sitting quietly at the edge of the screen.",
                    46.0,
                    26.0,
                ) && ui::switch(ui, r, &mut self.autostart, "autostart", &pal)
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
                if let Some(r) = rows.row(
                    ui,
                    "Hover delay",
                    "How long the pointer rests on the island before it opens.",
                    230.0,
                    26.0,
                ) {
                    let v = self.store.settings.hover_delay_ms as f32;
                    changed |= slider_value(ui, r, v, 50.0, 600.0, "hover", &pal, |v| {
                        format!("{:.0} ms", v)
                    })
                    .map(|v| self.store.settings.hover_delay_ms = (v / 10.0).round() as u32 * 10)
                    .is_some();
                }
                if let Some(r) = rows.row(ui, "Slim strip under full windows", "When a maximized window covers the screen, the island shrinks to a thin line so it never hides tabs or toolbars.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.slim_when_covered, "slim", &pal);
                }
                if let Some(r) = rows.row(ui, "Hidden until hover", "Nothing on screen until the pointer rests where the island would be; then the card opens as usual. Pop-ups, calls, recording and downloads still show.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.hidden_until_hover, "peek", &pal);
                }
                if let Some(r) = rows.row(ui, "Reverse scrolling", "Turns the wheel the other way over the island: its lists, tabs and the volume (scroll on the closed island). For when your mouse's own app already reverses it.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.reverse_scroll, "rev-scroll", &pal);
                }
                if let Some(r) = rows.row(ui, "Hide for full-screen apps", "Games, videos and slideshows running full screen get the whole screen; the island comes back when they end.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.hide_fullscreen, "hide-full", &pal);
                }
                if let Some(r) = rows.row(ui, "Draw with the processor", "For a black box around the island or flicker, which usually come from the graphics card's driver. Costs a bit more processor. Applies when Brim next starts: quit it from the tray and open it again.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.draw_on_cpu, "draw-cpu", &pal);
                }
                rows.section(ui, "Per-app rules");
                let front = self.watch.front.lock().unwrap().clone();
                let mut remove = None;
                for (i, rule) in self.store.settings.app_rules.iter_mut().enumerate() {
                    let title = if rule.app.trim().is_empty() {
                        "New rule".to_string()
                    } else {
                        rule.app.clone()
                    };
                    if let Some(r) = rows.row(
                        ui,
                        &title,
                        "The program's name as Windows shows it in Task Manager, without .exe.",
                        330.0,
                        26.0,
                    ) {
                        let name = Rect::from_min_size(r.min, Vec2::new(110.0, r.height()));
                        changed |= text_field(ui, name, &mut rule.app, "Photoshop", &pal);
                        use crate::store::RuleAction;
                        const ALL: [RuleAction; 3] =
                            [RuleAction::Show, RuleAction::Slim, RuleAction::Hide];
                        let seg = Rect::from_min_max(
                            Pos2::new(name.right() + 8.0, r.top()),
                            Pos2::new(r.right() - 34.0, r.bottom()),
                        );
                        if let Some(k) = ui::segmented(
                            ui,
                            seg,
                            &["Show", "Slim", "Hide"],
                            ALL.iter().position(|x| *x == rule.what),
                            &format!("rule-{i}"),
                            &pal,
                        ) {
                            rule.what = ALL[k];
                            changed = true;
                        }
                        if ui::icon_button(
                            ui,
                            Pos2::new(r.right() - 13.0, r.center().y),
                            22.0,
                            crate::icons::Icon::X,
                            9.0,
                            pal.text,
                            Some(pal.chip),
                            pal.tile_hover,
                        )
                        .clicked()
                        {
                            remove = Some(i);
                        }
                    }
                }
                if let Some(i) = remove {
                    self.store.settings.app_rules.remove(i);
                    changed = true;
                }
                if let Some(r) = rows.row(ui, "Add rule", "What the island does while an app is in front: show as usual, rest as a slim line, or hide.", 80.0, 26.0)
                    && ui::chip(ui, r, "Add", false, &pal).clicked()
                {
                    // Start from the app last in front other than Brim, when there is one.
                    let app = if front.eq_ignore_ascii_case("brim") { String::new() } else { front };
                    self.store.settings.app_rules.push(crate::store::AppRule { app, what: crate::store::RuleAction::Hide });
                    changed = true;
                }
                if let Some(r) = rows.row(ui, "Gamer overlay", "In full-screen games, a slim strip of FPS, CPU, GPU, RAM, download and the time instead of hiding. Set the game to borderless or windowed full screen: nothing can draw over exclusive full screen.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.gamer_overlay, "overlay", &pal);
                }
                if self.store.settings.gamer_overlay {
                    if let Some(r) = rows.row(
                        ui,
                        "Over every full-screen app",
                        "Browsers and videos too, not only games.",
                        46.0,
                        26.0,
                    ) {
                        changed |= ui::switch(
                            ui,
                            r,
                            &mut self.store.settings.overlay_any_fullscreen,
                            "overlay-any",
                            &pal,
                        );
                    }
                    if let Some(r) = rows.row(ui, "Show it everywhere", "Keep the strip up all the time, on the desktop too. Point at it and the card opens as usual.", 46.0, 26.0) {
                        changed |= ui::switch(ui, r, &mut self.store.settings.overlay_everywhere, "overlay-all", &pal);
                    }
                    {
                        use crate::fps::State;
                        let state = self.fps.as_ref().map(|f| f.state.lock().unwrap().clone());
                        let desc = match (&state, self.fps_asked) {
                            (Some(State::NeedsPermission), false) => "Counting a game's frames needs a one-time permission: Allow adds you to Windows' Performance Log Users group, after Windows asks for an admin's OK.".to_string(),
                            (Some(State::NeedsPermission), true) => "If you allowed it, sign out of Windows and back in, then quit and reopen Brim. Until then FPS shows a dash.".to_string(),
                            (Some(State::Failed(e)), _) => e.clone(),
                            (Some(State::Counting), _) => "Counting. Games drawn with Direct3D show their frames per second; others show a dash.".to_string(),
                            _ => "Frames per second of the game in front. Turn FPS on below.".to_string(),
                        };
                        if let Some(r) = rows.row(ui, "FPS counter", &desc, 90.0, 30.0)
                            && state == Some(State::NeedsPermission)
                            && ui::button(
                                ui,
                                r,
                                "fps-allow",
                                None,
                                "Allow…",
                                pal.tile,
                                pal.tile_hover,
                                pal.text,
                                theme::semibold(12.0),
                                15.0,
                            )
                            .clicked()
                        {
                            crate::fps::ask_permission();
                            self.fps_asked = true;
                        }
                    }
                    for (key, title) in [
                        ("fps", "FPS"),
                        ("cpu", "CPU"),
                        ("gpu", "GPU"),
                        ("ram", "RAM"),
                        ("down", "Download"),
                        ("up", "Upload"),
                        ("clock", "Clock"),
                    ] {
                        if let Some(r) = rows.row(ui, title, "", 46.0, 26.0) {
                            let show = &mut self.store.settings.overlay_show;
                            let mut on = show.iter().any(|k| k == key);
                            if ui::switch(ui, r, &mut on, &format!("overlay-{key}"), &pal) {
                                show.retain(|k| k != key);
                                if on {
                                    show.push(key.to_string());
                                }
                                changed = true;
                            }
                        }
                    }
                    if let Some(r) = rows.row(
                        ui,
                        "Usage bars",
                        "A thin bar under CPU, GPU and RAM.",
                        46.0,
                        26.0,
                    ) {
                        changed |= ui::switch(
                            ui,
                            r,
                            &mut self.store.settings.overlay_bars,
                            "overlay-bars",
                            &pal,
                        );
                    }
                    if let Some(r) = rows.row(ui, "Strip background", "Black reads over any game. Glass keeps the island's own surface. None leaves only the text.", 210.0, 30.0) {
                        let sel = Some(self.store.settings.overlay_bg as usize);
                        if let Some(i) = ui::segmented(ui, r, &["Black", "Glass", "None"], sel, "overlay-bg", &pal) {
                            self.store.settings.overlay_bg = i as u8;
                            changed = true;
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "When nothing's on", "With no music, timer or recording, the island can rest as a slim line or keep a pet that walks about, sits, blinks and naps.", 240.0, 30.0) {
                    use crate::pet::Pet;
                    const ALL: [Option<Pet>; 4] = [None, Some(Pet::Cat), Some(Pet::Dog), Some(Pet::Bunny)];
                    let sel = ALL.iter().position(|p| *p == self.store.settings.pet);
                    if let Some(i) = ui::segmented(ui, r, &["Nothing", "Cat", "Dog", "Bunny"], sel, "pet", &pal) {
                        self.store.settings.pet = ALL[i];
                        changed = true;
                    }
                }
                rows.section(ui, "Data");
                if let Some(r) = rows.row(
                    ui,
                    "Clipboard history",
                    "Remove every clip that isn't pinned.",
                    90.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "clear-hist",
                    None,
                    "Clear",
                    pal.tile,
                    pal.tile_hover,
                    pal.text,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
                {
                    self.store.clear_clips();
                    changed = true;
                }
                if let Some(r) = rows.row(
                    ui,
                    "Data folder",
                    "Settings, clipboard pictures and the island's log live here.",
                    90.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "data",
                    None,
                    "Open",
                    pal.tile,
                    pal.tile_hover,
                    pal.text,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
                {
                    let _ = std::fs::create_dir_all(store::data_dir());
                    sys::open(&store::data_dir().display().to_string());
                }
            }
            Page::Appearance => {
                rows.section(ui, "Appearance");
                if let Some(r) = rows.row(ui, "Surface", "The colour of the island and this window. Glass, Acrylic and Candy glass blur what's behind the island; they keep it out of screenshots and recordings so it never blurs itself.", 300.0, 190.0) {
                    for (i, s) in Surface::ALL.iter().enumerate() {
                        let cell = Rect::from_min_size(r.min + Vec2::new((i % 4) as f32 * 76.0, (i / 4) as f32 * 66.0), Vec2::new(68.0, 58.0));
                        if surface_swatch(ui, cell, *s, self.store.settings.surface == *s, &pal) {
                            self.store.settings.surface = *s;
                            changed = true;
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "Glass blur", "How softly the see-through surfaces blur what's behind the island. Lower is clearer.", 230.0, 26.0) {
                    let v = self.store.settings.glass_blur as f32;
                    changed |= slider_value(ui, r, v, 0.0, 100.0, "glass-blur", &pal, |v| format!("{:.0}%", v)).map(|v| self.store.settings.glass_blur = v.round() as u32).is_some();
                }
                if let Some(r) = rows.row(
                    ui,
                    "Accent",
                    "The dot under the open tab, the visualizer, progress and highlights.",
                    300.0,
                    26.0,
                ) {
                    for (i, a) in Accent::ALL.iter().enumerate() {
                        let c = r.left_center() + Vec2::new(12.0 + i as f32 * 27.6, 0.0);
                        let h = ui::hit(
                            ui,
                            Rect::from_center_size(c, Vec2::splat(24.0)),
                            ("accent", i),
                        );
                        let p = ui.painter();
                        p.circle_filled(c, 9.0, a.color());
                        if self.store.settings.accent == *a {
                            p.circle_stroke(c, 11.5, Stroke::new(2.0, pal.icon_on));
                        } else if h.hovered() {
                            p.circle_stroke(c, 11.5, Stroke::new(1.0, pal.dim));
                        }
                        if h.on_hover_text(crate::i18n::tr(a.label())).clicked() {
                            self.store.settings.accent = *a;
                            changed = true;
                        }
                    }
                }
                let font = self.store.settings.font.clone();
                let desc = if font.is_empty() || self.geist {
                    "System is Segoe UI. The others are used when their font files (from Google Fonts, static .ttf or .otf) are in %APPDATA%\\Brim\\fonts.".to_string()
                } else {
                    let stem = font.replace(' ', "");
                    format!(
                        "{font} isn't there yet, so Segoe UI stands in: put {stem}-Regular (and -Medium, -SemiBold, -Bold if you have them) in %APPDATA%\\Brim\\fonts."
                    )
                };
                if let Some(r) = rows.row(ui, "Font", &desc, 270.0, 58.0) {
                    // Two rows of four: System and the six families.
                    let names: Vec<&str> = std::iter::once("System").chain(crate::FONTS).collect();
                    let sel = if font.is_empty() {
                        Some(0)
                    } else {
                        crate::FONTS.iter().position(|f| *f == font).map(|i| i + 1)
                    };
                    let (top, bottom) = (
                        Rect::from_min_size(r.min, Vec2::new(r.width(), 26.0)),
                        Rect::from_min_size(
                            r.min + Vec2::new(0.0, 32.0),
                            Vec2::new(r.width() * 3.0 / 4.0, 26.0),
                        ),
                    );
                    let picked =
                        ui::segmented(ui, top, &names[..4], sel.filter(|i| *i < 4), "font-a", &pal)
                            .or_else(|| {
                                ui::segmented(
                                    ui,
                                    bottom,
                                    &names[4..],
                                    sel.filter(|i| *i >= 4).map(|i| i - 4),
                                    "font-b",
                                    &pal,
                                )
                                .map(|i| i + 4)
                            });
                    if let Some(i) = picked {
                        self.store.settings.font = if i == 0 {
                            String::new()
                        } else {
                            crate::FONTS[i - 1].to_string()
                        };
                        self.geist = install_fonts(&ctx, &self.store.settings.font);
                        changed = true;
                    }
                }
                rows.section(ui, "Music");
                if let Some(r) = rows.row(ui, "Music from", "Which players the music card follows, so a video in the browser or a game doesn't take it over.", 270.0, 30.0) {
                    if let Some(i) = ui::segmented(ui, r, &["Every app", "Only these", "All but these"], Some(self.store.settings.music_from.min(2) as usize), "music-from", &pal) {
                        self.store.settings.music_from = i as u8;
                        changed = true;
                    }
                }
                if self.store.settings.music_from != 0 {
                    let playing = self.media.lock().unwrap().app_name();
                    let desc = if playing.is_empty() {
                        "Names separated by commas, as Windows reports them.".to_string()
                    } else {
                        crate::i18n::trf(
                            "Names separated by commas. Playing now: {}.",
                            &[&(playing)],
                        )
                    };
                    if let Some(r) = rows.row(ui, "Apps", &desc, 230.0, 26.0) {
                        changed |= text_field(
                            ui,
                            r,
                            &mut self.store.settings.music_apps,
                            "Spotify, foobar2000",
                            &pal,
                        );
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Visualizer",
                    "What moves on the resting pill while music plays.",
                    200.0,
                    30.0,
                ) {
                    let sel = if self.store.settings.visualizer == Visualizer::Pixels {
                        0
                    } else {
                        1
                    };
                    if let Some(i) =
                        ui::segmented(ui, r, &["Pixels", "Bars"], Some(sel), "vis", &pal)
                    {
                        self.store.settings.visualizer = if i == 0 {
                            Visualizer::Pixels
                        } else {
                            Visualizer::Bars
                        };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Progress bar",
                    "How the music card shows the song's progress. Wave ripples while playing and goes flat on pause; Pixels glimmer up to a bright head; Comet trails a fading tail and a beating head; Song shape draws the song as a row of bars; Simple is a plain line; Hearts fill in one at a time.",
                    270.0,
                    62.0,
                ) {
                    let cur = Progress::ALL.iter().position(|x| *x == self.store.settings.progress);
                    for (row, range) in [(0, 0..3), (1, 3..6)] {
                        let rr = Rect::from_min_size(r.min + Vec2::new(0.0, row as f32 * 32.0), Vec2::new(r.width(), 30.0));
                        let labels: Vec<&str> = Progress::ALL[range.clone()].iter().map(|x| x.label()).collect();
                        let sel = cur.filter(|c| range.contains(c)).map(|c| c - range.start);
                        if let Some(i) = ui::segmented(ui, rr, &labels, sel, &format!("prog{row}"), &pal) {
                            self.store.settings.progress = Progress::ALL[range.start + i];
                            changed = true;
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "Music background", "Soft streaks of the cover's colours behind the music card, or the plain surface.", 200.0, 30.0) {
                    let sel = if self.store.settings.music_background == MusicBackground::Album { 0 } else { 1 };
                    if let Some(i) = ui::segmented(ui, r, &["Cover", "Plain"], Some(sel), "bg", &pal) {
                        self.store.settings.music_background = if i == 0 { MusicBackground::Album } else { MusicBackground::Plain };
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Lyrics in the pill", "While a song plays, the line being sung shows in the pill. Lyrics come from LRCLIB; only the song's name and artist leave this PC.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.lyrics_in_pill, "lyrics-pill", &pal);
                }
                if let Some(r) = rows.row(
                    ui,
                    "Song title in the pill",
                    "Show the song's name between the cover and the visualizer.",
                    46.0,
                    26.0,
                ) {
                    changed |= ui::switch(
                        ui,
                        r,
                        &mut self.store.settings.title_in_pill,
                        "title-pill",
                        &pal,
                    );
                }
                rows.section(ui, "Motion");
                if let Some(r) = rows.row(ui, "Motion", "Fluid springs open with a little bounce at the screen's full frame rate. Balanced bounces less and draws at 60 frames a second. Battery saver doesn't bounce, draws at 30 and slows the ambient effects.", 270.0, 30.0) {
                    use crate::store::Motion;
                    const ALL: [Motion; 3] = [Motion::Fluid, Motion::Balanced, Motion::BatterySaver];
                    let sel = ALL.iter().position(|m| *m == self.store.settings.motion);
                    if let Some(i) = ui::segmented(ui, r, &["Fluid", "Balanced", "Battery saver"], sel, "motion", &pal) {
                        self.store.settings.motion = ALL[i];
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Animation speed",
                    "How quickly the island grows open and shrinks back.",
                    240.0,
                    30.0,
                ) {
                    use crate::store::AnimSpeed;
                    const ALL: [AnimSpeed; 3] =
                        [AnimSpeed::Relaxed, AnimSpeed::Normal, AnimSpeed::Quick];
                    let sel = ALL
                        .iter()
                        .position(|m| *m == self.store.settings.anim_speed);
                    if let Some(i) =
                        ui::segmented(ui, r, &["Relaxed", "Normal", "Quick"], sel, "speed", &pal)
                    {
                        self.store.settings.anim_speed = ALL[i];
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Corners",
                    "From square to fully round. The pill and the open card both follow it.",
                    230.0,
                    26.0,
                ) {
                    let v = self.store.settings.corners * 100.0;
                    if let Some(v) = slider_value(ui, r, v, 0.0, 100.0, "corners", &pal, |v| {
                        format!("{:.0}%", v)
                    }) {
                        self.store.settings.corners = (v / 100.0).clamp(0.0, 1.0);
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Size",
                    "The pill, the card, this window and all their text scale together.",
                    270.0,
                    30.0,
                ) {
                    const SIZES: [f32; 4] = [0.9, 1.0, 1.15, 1.3];
                    let sel = SIZES
                        .iter()
                        .position(|s| (s - self.store.settings.size).abs() < 0.01);
                    if let Some(i) =
                        ui::segmented(ui, r, &["90%", "100%", "115%", "130%"], sel, "size", &pal)
                    {
                        self.store.settings.size = SIZES[i];
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Open size",
                    "How big the card is when the island opens. The resting pill keeps its size.",
                    270.0,
                    30.0,
                ) {
                    const SIZES: [f32; 4] = [0.9, 1.0, 1.15, 1.3];
                    let sel = SIZES
                        .iter()
                        .position(|s| (s - self.store.settings.open_size).abs() < 0.01);
                    if let Some(i) = ui::segmented(
                        ui,
                        r,
                        &["90%", "100%", "115%", "130%"],
                        sel,
                        "open-size",
                        &pal,
                    ) {
                        self.store.settings.open_size = SIZES[i];
                        changed = true;
                    }
                }
                rows.section(ui, "Accessibility");
                if let Some(r) = rows.row(ui, "Reduce motion", "No bounce when the island opens or closes, and nothing pulses, drifts or shimmers. Also on whenever Windows' Animation effects are off.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.reduce_motion, "reduce", &pal);
                }
                if let Some(r) = rows.row(ui, "Higher contrast text", "Secondary text is drawn brighter on the island and here. Also on whenever a Windows contrast theme is.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.high_contrast, "contrast", &pal);
                }
                if let Some(r) = rows.row(ui, "Keep notices longer", "Pop-ups, notifications and other notices stay on the island twice as long, so there's time to read them.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.keep_notices_longer, "longer", &pal);
                }
            }
            Page::Island => {
                rows.section(ui, "Place");
                if let Some(r) = rows.row(ui, "Position", "Top centre, or upright against the left or right side of the screen, where it opens sideways into the same card.", 230.0, 30.0) {
                    const ALL: [Position; 3] = [Position::Top, Position::Left, Position::Right];
                    let sel = ALL.iter().position(|p| *p == self.store.settings.position);
                    if let Some(i) = ui::segmented(ui, r, &["Top", "Left", "Right"], sel, "pos", &pal) {
                        self.store.settings.position = ALL[i];
                        changed = true;
                    }
                }
                if self.store.settings.position == Position::Top
                    && let Some(r) = rows.row(
                        ui,
                        "Along the top",
                        "Where on the top edge the island sits.",
                        230.0,
                        30.0,
                    )
                {
                    const AT: [u8; 3] = [1, 0, 2];
                    let sel = AT.iter().position(|a| *a == self.store.settings.top_align);
                    if let Some(i) =
                        ui::segmented(ui, r, &["Left", "Centre", "Right"], sel, "top-align", &pal)
                    {
                        self.store.settings.top_align = AT[i];
                        changed = true;
                    }
                }
                if self.store.settings.position != Position::Top
                    && let Some(r) = rows.row(ui, "Height on the side", "From the top of the screen to the bottom. The middle stays clear of Start, close buttons and window snapping in the corners.", 230.0, 26.0)
                {
                    changed |= slider_value(ui, r, self.store.settings.side_height * 100.0, 10.0, 90.0, "side-h", &pal, |v| format!("{:.0}%", v)).map(|v| self.store.settings.side_height = v.round() / 100.0).is_some();
                }
                if let Some(r) = rows.row(ui, "Notch", "At the top, sit flush against the screen's edge like a notch, square on top with curved shoulders, instead of a floating pill.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.notch, "notch", &pal);
                }
                if let Some(r) = rows.row(
                    ui,
                    "Distance from the edge",
                    "Space between the screen's edge and the island.",
                    230.0,
                    26.0,
                ) {
                    changed |= slider_value(
                        ui,
                        r,
                        self.store.settings.edge_gap,
                        0.0,
                        24.0,
                        "gap",
                        &pal,
                        |v| format!("{:.0} px", v),
                    )
                    .map(|v| self.store.settings.edge_gap = v.round())
                    .is_some();
                }
                let all = sys::screens();
                let lines = all.len().div_ceil(2) as f32;
                if let Some(r) = rows.row(ui, "Screen", "Which screen the island sits on. Every screen puts an island on each one; a full-screen app puts away only the one on its screen. An unplugged screen hands it to the main one.", 300.0, 26.0 + 30.0 * lines) {
                    let st = &mut self.store.settings;
                    let top = Rect::from_min_size(r.min, Vec2::new(r.width(), 26.0));
                    let sel = if st.every_screen { Some(1) } else { (st.screen == 0).then_some(0) };
                    if let Some(i) = ui::segmented(ui, top, &["Main", "Every screen"], sel, "screen-top", &pal) {
                        st.every_screen = i == 1;
                        st.screen = 0;
                        changed = true;
                    }
                    for (row, pair) in all.chunks(2).enumerate() {
                        let labels: Vec<String> = pair.iter().enumerate().map(|(j, m)| crate::i18n::trf("Screen {} · {} × {}", &[&(row * 2 + j + 1), &(m.1[2] - m.1[0]), &(m.1[3] - m.1[1])])).collect();
                        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                        let at = Rect::from_min_size(r.min + Vec2::new(0.0, 30.0 * (row + 1) as f32), Vec2::new(r.width() * pair.len() as f32 / 2.0, 26.0));
                        let sel = (!st.every_screen && st.screen > row * 2).then(|| st.screen - 1 - row * 2).filter(|&i| i < pair.len());
                        if let Some(i) = ui::segmented(ui, at, &labels, sel, &format!("screen-{row}"), &pal) {
                            st.every_screen = false;
                            st.screen = row * 2 + i + 1;
                            changed = true;
                        }
                    }
                }
                rows.section(ui, "Pop-ups");
                if let Some(r) = rows.row(ui, "Notification pop-up", "New notifications and things Brim saves show on the closed island for a moment. Rest on it to open them.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.notification_pop, "pop", &pal);
                }
                if let Some(r) =
                    rows.row(ui, "Pop-up time", "How long a pop-up stays.", 230.0, 26.0)
                {
                    changed |= slider_value(
                        ui,
                        r,
                        self.store.settings.notification_seconds as f32,
                        2.0,
                        10.0,
                        "pop-secs",
                        &pal,
                        |v| format!("{:.0} s", v),
                    )
                    .map(|v| self.store.settings.notification_seconds = v.round() as u32)
                    .is_some();
                }
                if let Some(r) = rows.row(
                    ui,
                    "Volume",
                    "Show the volume on the island when it changes.",
                    46.0,
                    26.0,
                ) {
                    changed |=
                        ui::switch(ui, r, &mut self.store.settings.volume_hud, "vol-hud", &pal);
                }
                if let Some(r) = rows.row(
                    ui,
                    "Hide the Windows volume pop-up",
                    "Brim takes the volume keys itself, so only the island shows the change.",
                    46.0,
                    26.0,
                ) {
                    changed |= ui::switch(
                        ui,
                        r,
                        &mut self.store.settings.hide_volume_popup,
                        "vol-hide",
                        &pal,
                    );
                }
                if let Some(r) = rows.row(
                    ui,
                    "Caps Lock, Num Lock and Scroll Lock",
                    "Show when they turn on or off.",
                    46.0,
                    26.0,
                ) {
                    changed |=
                        ui::switch(ui, r, &mut self.store.settings.lock_hud, "lock-hud", &pal);
                }
                if let Some(r) = rows.row(ui, "Brightness, battery and sound output", "Show the brightness when it changes, when the PC is plugged in or out or its battery runs low, and which speakers or headphones now play the sound.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.system_hud, "sys-hud", &pal);
                }
                if let Some(r) = rows.row(ui, "Bluetooth devices", "Connecting and disconnecting, with the charge, for devices that report one to Windows.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.bluetooth_hud, "bt-hud", &pal);
                }
                rows.section(ui, "Live activities");
                if let Some(r) = rows.row(
                    ui,
                    "Calls",
                    "While another app uses the microphone, the island shows it with a call timer.",
                    46.0,
                    26.0,
                ) {
                    changed |= ui::switch(
                        ui,
                        r,
                        &mut self.store.settings.call_activity,
                        "call-act",
                        &pal,
                    );
                }
                if let Some(r) = rows.row(ui, "Downloads", "While a browser downloads into your Downloads folder, the island shows the file and its size so far, then tells you when it's done.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.download_activity, "dl-act", &pal);
                }
                if let Some(r) = rows.row(ui, "Camera and microphone dots", "A green dot while another app uses the camera, an orange one for the microphone.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.sensor_dot, "sensor-dot", &pal);
                }
                if self.store.settings.sensor_dot
                    && let Some(r) = rows.row(ui, "Ignore these apps", "Apps that keep the microphone or camera open in the background, by name and separated by commas, so only real use lights the dot.", 230.0, 26.0)
                {
                    changed |= text_field(ui, r, &mut self.store.settings.sensor_ignore, "Discord, obs64", &pal);
                }
            }
            Page::Panels => {
                rows.section(ui, "Tabs");
                for tab in Tab::ALL {
                    let desc = match tab {
                        Tab::Music => "What's playing in any app, with controls.",
                        Tab::Web => "Your sites in a small browser under the island, signed in.",
                        Tab::Notifications => "What the island has announced, newest first.",
                        Tab::Files => "A shelf for files, and Send to phone.",
                        Tab::Clipboard => "What you copied, ready to copy again.",
                        Tab::Widgets => "Today, a focus timer, weather and system stats.",
                        Tab::Controls => "Brightness, volume, radios and power mode.",
                        Tab::Launcher => "Screenshot, snip, record, and six favourites.",
                        Tab::Deck => "Your phone as a touchpad and remote.",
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
                rows.section(ui, "Web extensions");
                {
                    let id = egui::Id::unique("ext-link");
                    let mut link = ui
                        .data_mut(|d| d.get_temp::<String>(id))
                        .unwrap_or_default();
                    let valid = crate::tabs::web::store_link(&link);
                    let desc = if link.trim().is_empty() || valid.is_some() {
                        "Paste its Chrome Web Store or Edge Add-ons link, then press Add on the page that opens. Ad blockers and Dark Reader suit best: site windows have no toolbar."
                    } else {
                        "That isn't a Chrome Web Store or Edge Add-ons link to an extension's page."
                    };
                    if let Some(r) = rows.row(ui, "Add an extension", desc, 240.0, 30.0) {
                        let field =
                            Rect::from_min_size(r.min, Vec2::new(r.width() - 64.0, r.height()));
                        text_field(
                            ui,
                            field,
                            &mut link,
                            "chromewebstore.google.com/detail/…",
                            &pal,
                        );
                        let add =
                            Rect::from_min_max(Pos2::new(field.right() + 8.0, r.top()), r.max);
                        if ui::button(
                            ui,
                            add,
                            "ext-add",
                            None,
                            "Add",
                            pal.tile,
                            pal.tile_hover,
                            pal.text,
                            theme::semibold(12.0),
                            15.0,
                        )
                        .clicked()
                            && let Some(url) = &valid
                        {
                            if crate::tabs::web::open_store_page(url) {
                                link.clear();
                            } else {
                                sys::open(url);
                            }
                        }
                        ui.data_mut(|d| d.insert_temp(id, link));
                    }
                }
                if let Some(r) = rows.row(ui, "Load an unpacked folder", "A folder with a manifest.json, for an extension that isn't in a store or one you're making. Loads the next time the site window opens.", 140.0, 30.0)
                    && ui::button(ui, r, "ext-folder", None, "Choose folder…", pal.tile, pal.tile_hover, pal.text, theme::semibold(12.0), 15.0).clicked()
                {
                    let (tx, ctx) = (self.inbox_tx.clone(), ui.ctx().clone());
                    sys::pick_folder("Choose an unpacked extension", move |picked| {
                        if let Some(f) = picked.into_iter().next() {
                            let _ = tx.send(crate::Inbox::WebExtension(f));
                            ctx.request_repaint();
                        }
                    });
                }
                let mut forget = None;
                for (i, folder) in self.store.settings.web_extensions.iter().enumerate() {
                    let path = std::path::Path::new(folder);
                    let name = path
                        .file_name()
                        .map_or(folder.clone(), |n| n.to_string_lossy().into_owned());
                    let desc = if crate::tabs::web::extension_ok(folder) {
                        folder.clone()
                    } else {
                        format!("{folder} · no manifest.json here, so it isn't loaded")
                    };
                    if let Some(r) = rows.row(ui, &name, &desc, 80.0, 26.0)
                        && ui::button(
                            ui,
                            r,
                            &format!("ext-rm-{i}"),
                            None,
                            "Remove",
                            pal.tile,
                            pal.tile_hover,
                            pal.text,
                            theme::semibold(12.0),
                            13.0,
                        )
                        .clicked()
                    {
                        forget = Some(i);
                    }
                }
                if let Some(i) = forget {
                    self.store.settings.web_extensions.remove(i);
                    changed = true;
                }
                rows.section(ui, "Clipboard");
                if let Some(r) = rows.row(
                    ui,
                    "Keep",
                    "How many clips to keep. Pinned clips don't count and never expire.",
                    230.0,
                    26.0,
                ) {
                    let v = self.store.settings.clip_limit as f32;
                    if let Some(v) = slider_value(ui, r, v, 3.0, 50.0, "clip-limit", &pal, |v| {
                        format!("{:.0}", v)
                    }) {
                        self.store.settings.clip_limit = v.round() as usize;
                        self.store.trim_clips(store::now_secs());
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Forget after",
                    "Clips older than this are dropped.",
                    230.0,
                    26.0,
                ) {
                    let v = self.store.settings.clip_hours as f32;
                    if let Some(v) = slider_value(ui, r, v, 1.0, 48.0, "clip-hours", &pal, |v| {
                        format!("{:.0} h", v)
                    }) {
                        self.store.settings.clip_hours = v.round() as u32;
                        self.store.trim_clips(store::now_secs());
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Layout",
                    "Cards in a row, or a compact list.",
                    200.0,
                    30.0,
                ) {
                    let sel = if self.store.settings.clip_layout == ClipLayout::Cards {
                        0
                    } else {
                        1
                    };
                    if let Some(i) =
                        ui::segmented(ui, r, &["Cards", "List"], Some(sel), "clip-layout", &pal)
                    {
                        self.store.settings.clip_layout = if i == 0 {
                            ClipLayout::Cards
                        } else {
                            ClipLayout::List
                        };
                        changed = true;
                    }
                }
                rows.section(ui, "Notifications");
                let status = self.notify.lock().unwrap().error.clone();
                let desc = status.unwrap_or_else(|| {
                    "Copy Windows notifications into the island and its Notifications tab.".into()
                });
                if let Some(r) = rows.row(ui, "Clock times", "Notifications show the time they came in, like 14:05, instead of how long ago.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.clock_times, "clock-times", &pal);
                }
                if let Some(r) = rows.row(ui, "Mirror Windows notifications", &desc, 46.0, 26.0)
                    && ui::switch(ui, r, &mut self.store.settings.notifications, "notes", &pal)
                {
                    self.notify_on.store(
                        self.store.settings.notifications,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    changed = true;
                }
                let desc = match &self.hook {
                    Some(Err(e)) => crate::i18n::trf("{}. Restart Brim once it's free.", &[&(e)]),
                    _ => format!(
                        "Scripts on this PC can POST JSON like {{\"title\":\"Build done\",\"body\":\"3 warnings\"}} to http://127.0.0.1:{}/notify and it shows on the island; add \"file\" to put a finished file on the shelf. Web pages can't.",
                        self.store.settings.notify_port
                    ),
                };
                if let Some(r) = rows.row(ui, "Notices from scripts", &desc, 46.0, 26.0) {
                    changed |= ui::switch(
                        ui,
                        r,
                        &mut self.store.settings.notify_endpoint,
                        "hook",
                        &pal,
                    );
                }
                if self.store.settings.notify_endpoint
                    && let Some(r) = rows.row(
                        ui,
                        "Port",
                        "Takes effect when Brim next starts.",
                        120.0,
                        26.0,
                    )
                {
                    // The draft lives in egui's memory, so a half-typed port isn't thrown away.
                    let id = ui.scope_id().with("notify-port-draft");
                    let mut text = ui
                        .data_mut(|d| d.get_temp::<String>(id))
                        .unwrap_or_else(|| self.store.settings.notify_port.to_string());
                    if text_field(ui, r, &mut text, "47823", &pal)
                        && let Ok(n) = text.trim().parse::<u16>()
                        && n >= 1024
                    {
                        self.store.settings.notify_port = n;
                        changed = true;
                    }
                    ui.data_mut(|d| d.insert_temp(id, text));
                }
                rows.section(ui, "AI agents");
                if let Some(r) = rows.row(ui, "Show AI agents", "Coding agents on the island: the pill shows one at work, and a notice says when one needs you. Claude Code connects below; your own harness can post its hook input to /agent on the notices port, naming itself in an X-Agent header.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.agents_on, "agents-on", &pal);
                }
                if self.store.settings.agents_on {
                    if let Some(r) = rows.row(
                        ui,
                        "Tell me when one finishes",
                        "A notice when an agent ends its turn, not only when it needs you.",
                        46.0,
                        26.0,
                    ) {
                        changed |= ui::switch(
                            ui,
                            r,
                            &mut self.store.settings.agents_finished,
                            "agents-done",
                            &pal,
                        );
                    }
                    let hooked = *self
                        .claude_hooked
                        .get_or_insert_with(crate::agents::claude_connected);
                    let desc = if hooked {
                        "Connected: Brim's hooks are in Claude Code's settings. Disconnect takes only those out.".to_string()
                    } else {
                        "Adds hooks to Claude Code's settings that tell Brim what it's doing. A copy of the file is kept first.".to_string()
                    };
                    if let Some(r) = rows.row(ui, "Claude Code", &desc, 100.0, 26.0)
                        && ui::chip(
                            ui,
                            r,
                            if hooked { "Disconnect" } else { "Connect" },
                            false,
                            &pal,
                        )
                        .clicked()
                    {
                        if let Err(e) =
                            crate::agents::set_claude(self.store.settings.notify_port, !hooked)
                        {
                            self.show_hud(crate::Hud::Message(crate::icons::Icon::Bell, e));
                        }
                        self.claude_hooked = None;
                    }
                }
                rows.section(ui, "OBS Studio");
                let o = self.obs.lock().unwrap().clone();
                let status = if !self.store.settings.obs_on {
                    "REC or LIVE with the time and scene in the pill, and shortcuts (under Keys) to start and stop them. In OBS, tick Tools → WebSocket Server Settings → Enable WebSocket server.".to_string()
                } else if o.connected {
                    crate::i18n::trf(
                        "Connected{}.",
                        &[&(if o.scene.is_empty() {
                            String::new()
                        } else {
                            format!(", on {}", o.scene)
                        })],
                    )
                } else {
                    o.error.unwrap_or_else(|| "Looking for OBS…".into())
                };
                if let Some(r) = rows.row(ui, "Connect to OBS", &status, 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.obs_on, "obs-on", &pal);
                }
                if self.store.settings.obs_on {
                    if let Some(r) = rows.row(ui, "Use OBS's own settings", "On: the port and password are read from OBS on this PC. Off: type them below.", 46.0, 26.0) {
                        changed |= ui::switch(ui, r, &mut self.store.settings.obs_auto, "obs-auto", &pal);
                    }
                    if !self.store.settings.obs_auto {
                        if let Some(r) = rows.row(
                            ui,
                            "Port",
                            "OBS's WebSocket port, 4455 unless changed.",
                            120.0,
                            26.0,
                        ) {
                            let id = ui.scope_id().with("obs-port-draft");
                            let mut text = ui
                                .data_mut(|d| d.get_temp::<String>(id))
                                .unwrap_or_else(|| self.store.settings.obs_port.to_string());
                            if text_field(ui, r, &mut text, "4455", &pal)
                                && let Ok(n) = text.trim().parse::<u16>()
                                && n > 0
                            {
                                self.store.settings.obs_port = n;
                                changed = true;
                            }
                            ui.data_mut(|d| d.insert_temp(id, text));
                        }
                        if let Some(r) = rows.row(ui, "Password", "Leave empty if authentication is off in OBS. Kept on this PC in Brim's settings.", 200.0, 26.0) {
                            changed |= text_field(ui, r, &mut self.store.settings.obs_password, "", &pal);
                        }
                    }
                }
                rows.section(ui, "Stream chat");
                let chat_error = self.chat.lock().unwrap().error.clone();
                let desc = chat_error.unwrap_or_else(|| "The channel name or its twitch.tv link. Read only, no sign-in: nothing can be posted.".into());
                if let Some(r) = rows.row(ui, "Twitch channel", &desc, 200.0, 26.0) {
                    changed |= text_field(
                        ui,
                        r,
                        &mut self.store.settings.twitch_channel,
                        "channel",
                        &pal,
                    );
                }
                if let Some(r) = rows.row(
                    ui,
                    "Show new messages on the island",
                    "Each new message shows for a few seconds while the island is closed.",
                    46.0,
                    26.0,
                ) {
                    changed |= ui::switch(
                        ui,
                        r,
                        &mut self.store.settings.chat_on_island,
                        "chat-island",
                        &pal,
                    );
                }
                rows.section(ui, "Recording and screenshots");
                if let Some(r) = rows.row(ui, "Export folders", "Where your editor writes its renders, separated by semicolons. A file growing there shows on the island like a download, and a pop-up says when it's done.", 230.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.export_dirs, r"D:\Renders", &pal);
                }
                if let Some(r) = rows.row(ui, "Night light warning", "When Photoshop, Lightroom, Premiere, Resolve, Capture One, Affinity, GIMP, Krita or Blender is in front with Night light on, the island says so, with a button that turns it off.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.night_light_warning, "night-warn", &pal);
                }
                if let Some(r) = rows.row(ui, "Media info on drop", "Drop one photo or video on the shelf and the island says its size, length and file size.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.media_info_on_drop, "media-info", &pal);
                }
                if let Some(r) = rows.row(
                    ui,
                    "Record the microphone",
                    "Your voice goes into screen recordings.",
                    46.0,
                    26.0,
                ) {
                    changed |=
                        ui::switch(ui, r, &mut self.store.settings.record_mic, "rec-mic", &pal);
                }
                if let Some(r) = rows.row(
                    ui,
                    "Record PC sound",
                    "What the PC plays goes into screen recordings too.",
                    46.0,
                    26.0,
                ) {
                    changed |= ui::switch(
                        ui,
                        r,
                        &mut self.store.settings.record_pc_sound,
                        "rec-pc",
                        &pal,
                    );
                }
                if let Some(r) = rows.row(
                    ui,
                    "Recordings",
                    "Saved as MP4 in Videos\\Brim.",
                    90.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "rec-folder",
                    None,
                    "Open",
                    pal.tile,
                    pal.tile_hover,
                    pal.text,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
                {
                    let d = crate::recorder::folder();
                    let _ = std::fs::create_dir_all(&d);
                    sys::open(&d.display().to_string());
                }
                if let Some(r) = rows.row(
                    ui,
                    "Screenshots",
                    "Saved as PNG in Pictures\\Screenshots, and put on the shelf.",
                    90.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "shot-folder",
                    None,
                    "Open",
                    pal.tile,
                    pal.tile_hover,
                    pal.text,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
                {
                    let d = sys::pictures_dir().join("Screenshots");
                    let _ = std::fs::create_dir_all(&d);
                    sys::open(&d.display().to_string());
                }
            }
            Page::Widgets => {
                rows.section(ui, "Day clock");
                if let Some(r) = rows.row(ui, "Day clock on the desktop", "The day, date and time in big letters on your wallpaper, under every window. Drag it to move it; scroll on it to resize it.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.day_clock, "day-clock", &pal);
                }
                if let Some(r) = rows.row(ui, "Size", "", 230.0, 26.0) {
                    changed |= slider_value(
                        ui,
                        r,
                        self.store.settings.day_clock_size * 100.0,
                        40.0,
                        300.0,
                        "dc-size",
                        &pal,
                        |v| format!("{:.0}%", v),
                    )
                    .map(|v| self.store.settings.day_clock_size = v / 100.0)
                    .is_some();
                }
                if let Some(r) = rows.row(ui, "Style", "Classic spaces the weekday out in big capitals. Big date puts the day's number large with the rest beside it. Stacked words gives the weekday, date and time a line each. Outline draws the weekday as hollow letters. Mono time shows the time in large even digits. Right-click the clock on the desktop to come back here.", 300.0, 56.0) {
                    use crate::desktop::DayClockStyle;
                    let sel = DayClockStyle::ALL.iter().position(|s| *s == self.store.settings.day_clock_style);
                    let (top, bottom) = (Rect::from_min_size(r.min, Vec2::new(r.width(), 26.0)), Rect::from_min_size(r.min + Vec2::new(0.0, 30.0), Vec2::new(r.width(), 26.0)));
                    if let Some(i) = ui::segmented(ui, top, &["Classic", "Big date", "Stacked words"], sel.filter(|&i| i < 3), "dc-style-a", &pal) {
                        self.store.settings.day_clock_style = DayClockStyle::ALL[i];
                        changed = true;
                    }
                    if let Some(i) = ui::segmented(ui, bottom, &["Outline", "Mono time"], sel.filter(|&i| i >= 3).map(|i| i - 3), "dc-style-b", &pal) {
                        self.store.settings.day_clock_style = DayClockStyle::ALL[i + 3];
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Colour", "Pick anywhere on the wheel: the middle is white. The bar under it goes from black to full brightness.", 150.0, 176.0) {
                    changed |= ui::color_wheel(ui, r, &mut self.store.settings.day_clock_color, "dc-colour");
                    let [cr, cg, cb] = self.store.settings.day_clock_color;
                    ui.painter().text(Pos2::new(r.center().x, r.bottom() + 8.0), Align2::CENTER_CENTER, format!("#{cr:02X}{cg:02X}{cb:02X}"), theme::mono(11.0), pal.dim);
                }
                rows.section(ui, "Live wallpaper");
                if let Some(r) = rows.row(ui, "Play a live wallpaper", "A video of your own plays behind the desktop icons, on the main screen. It pauses while a window covers the desktop or a game is in front, and gives its memory back after a minute nobody could see it.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.wallpaper_on, "wall-on", &pal);
                }
                {
                    let video = &self.store.settings.wallpaper_video;
                    let name = std::path::Path::new(video)
                        .file_name()
                        .map_or(crate::i18n::tr("No video chosen").to_string(), |n| {
                            n.to_string_lossy().into_owned()
                        });
                    let status = match (&self.wall, self.store.settings.wallpaper_on) {
                        (_, false) => "Off.".to_string(),
                        (Some(w), true) => w.status.lock().unwrap().clone(),
                        (None, true) => "Choose a video to start.".to_string(),
                    };
                    let desc = format!("MP4, MOV, MKV, WebM, WMV or AVI, played without sound. A video the size of your screen at 30 frames a second costs the least.
{name} · {status}");
                    if let Some(r) = rows.row(ui, "Video", &desc, 140.0, 30.0)
                        && ui::button(
                            ui,
                            r,
                            "wall-pick",
                            None,
                            "Choose a video…",
                            pal.tile,
                            pal.tile_hover,
                            pal.text,
                            theme::semibold(12.0),
                            15.0,
                        )
                        .clicked()
                    {
                        let (tx, ctx) = (self.inbox_tx.clone(), ui.ctx().clone());
                        sys::pick_files(false, "Choose a video", move |files| {
                            if let Some(f) = files.into_iter().next() {
                                let _ = tx.send(crate::Inbox::WallpaperVideo(f));
                                ctx.request_repaint();
                            }
                        });
                    }
                }
                let s = &mut self.store.settings;
                for (title, desc, id, lo, hi, v, fmt) in [
                    (
                        "Hue",
                        "Turns every colour around the colour wheel: 180 makes blue orange.",
                        "wall-hue",
                        0.0,
                        360.0,
                        &mut s.wallpaper_hue,
                        (|v: f32| format!("{v:.0}°")) as fn(f32) -> String,
                    ),
                    (
                        "Saturation",
                        "Less colour to the left, more to the right. 100 is the video as made.",
                        "wall-sat",
                        0.0,
                        200.0,
                        &mut s.wallpaper_saturation,
                        |v| format!("{v:.0}%"),
                    ),
                    (
                        "Brightness",
                        "Darker below 0, lighter above it.",
                        "wall-bright",
                        -100.0,
                        100.0,
                        &mut s.wallpaper_brightness,
                        |v| format!("{v:.0}"),
                    ),
                    (
                        "Contrast",
                        "100 is the video as made.",
                        "wall-contrast",
                        0.0,
                        200.0,
                        &mut s.wallpaper_contrast,
                        |v| format!("{v:.0}%"),
                    ),
                ] {
                    // Hue and brightness keep their own units; the others show as percent.
                    let k = if id == "wall-sat" || id == "wall-contrast" || id == "wall-bright" {
                        100.0
                    } else {
                        1.0
                    };
                    if let Some(r) = rows.row(ui, title, desc, 230.0, 26.0)
                        && let Some(nv) = slider_value(ui, r, *v * k, lo, hi, id, &pal, fmt)
                    {
                        *v = nv / k;
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "As made",
                    "All four back to the video's own colours.",
                    90.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "wall-reset",
                    None,
                    "Reset",
                    pal.tile,
                    pal.tile_hover,
                    pal.text,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
                {
                    let s = &mut self.store.settings;
                    (
                        s.wallpaper_hue,
                        s.wallpaper_saturation,
                        s.wallpaper_brightness,
                        s.wallpaper_contrast,
                    ) = (0.0, 1.0, 0.0, 1.0);
                    changed = true;
                }
                rows.section(ui, "Widgets tab");
                {
                    use crate::tabs::tiles::Widget;
                    let chosen = self.store.settings.widgets.clone();
                    rows.row(ui, "Four tiles", &crate::i18n::trf("{} of 4 chosen. Click a number to remove it, + to add; they show in the order you add them. Desk pins a tile to the desktop, under your windows; drag it there to move it.", &[&(chosen.len())]), 0.0, 0.0);
                    for w in Widget::ALL {
                        let (name, about) = w.about();
                        let at = chosen.iter().position(|c| *c == w);
                        if let Some(r) = rows.row(ui, name, about, 92.0, 26.0) {
                            let label = at.map_or("+".to_string(), |i| (i + 1).to_string());
                            let full = chosen.len() >= 4 && at.is_none();
                            let desk = self
                                .store
                                .settings
                                .desk_widgets
                                .iter()
                                .position(|d| d.widget == w);
                            let (desk_r, tab_r) = (
                                Rect::from_min_size(r.min, Vec2::new(54.0, 26.0)),
                                Rect::from_min_max(Pos2::new(r.right() - 32.0, r.top()), r.max),
                            );
                            // Each row's chips get their own id: their labels repeat from row to row.
                            let (tab_click, desk_click) = ui
                                .push_id(name, |ui| {
                                    let t = ui::chip(ui, tab_r, &label, at.is_some(), &pal)
                                        .on_hover_text(if full {
                                            crate::i18n::tr("Remove one first: the tab holds four")
                                        } else {
                                            crate::i18n::tr("On the Widgets tab")
                                        })
                                        .clicked();
                                    (
                                        t,
                                        ui::chip(ui, desk_r, "Desk", desk.is_some(), &pal)
                                            .on_hover_text(crate::i18n::tr("On the desktop"))
                                            .clicked(),
                                    )
                                })
                                .inner;
                            if desk_click {
                                let ds = &mut self.store.settings.desk_widgets;
                                match desk {
                                    Some(i) => {
                                        ds.remove(i);
                                    }
                                    // New ones line up down the left of the main screen.
                                    None => ds.push(crate::store::DeskWidget {
                                        widget: w,
                                        at: [40.0, 120.0 + 86.0 * ds.len() as f32],
                                    }),
                                }
                                changed = true;
                            }
                            if tab_click && !full {
                                let ws = &mut self.store.settings.widgets;
                                match at {
                                    Some(i) => {
                                        ws.remove(i);
                                    }
                                    None => ws.push(w),
                                }
                                changed = true;
                            }
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "Lock desktop widgets", "Pinned tiles and the day clock stay where they are; dragging them does nothing. Right-click a pinned tile to take it off the desktop.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.lock_desk, "lock-desk", &pal);
                }
                if !self.store.settings.desk_widgets.is_empty()
                    && let Some(r) = rows.row(
                        ui,
                        "Take all widgets off the desktop",
                        "The tiles leave the desktop; they stay on the Widgets tab.",
                        110.0,
                        30.0,
                    )
                    && ui::button(
                        ui,
                        r,
                        "desk-clear",
                        None,
                        "Take all off",
                        pal.tile,
                        pal.tile_hover,
                        pal.text,
                        theme::semibold(12.0),
                        15.0,
                    )
                    .clicked()
                {
                    self.store.settings.desk_widgets.clear();
                    changed = true;
                }
                if let Some(r) = rows.row(
                    ui,
                    "Countdown",
                    "What the Countdown widget counts down to: a trip, an exam, a launch.",
                    200.0,
                    26.0,
                ) {
                    changed |= text_field(
                        ui,
                        r,
                        &mut self.store.settings.countdown_label,
                        "Summer trip",
                        &pal,
                    );
                }
                if let Some(r) = rows.row(
                    ui,
                    "Countdown date",
                    "The day it counts to, written year-month-day, like 2026-12-25.",
                    200.0,
                    26.0,
                ) {
                    changed |= text_field(
                        ui,
                        r,
                        &mut self.store.settings.countdown_date,
                        "2026-12-25",
                        &pal,
                    );
                }
                if let Some(r) = rows.row(ui, "Sites to watch", "Up to three, separated by commas. The Website check widget asks each every minute whether it's up; only the address is sent, as any visit would.", 200.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.site_check, "example.com, github.com", &pal);
                }
                if let Some(r) = rows.row(ui, "Meeting clock", "In a call that overlaps an event on that calendar, the pill shows how long the meeting has left.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.meeting_clock, "meeting-clock", &pal);
                }
                if let Some(r) = rows.row(ui, "Calendar address", "For the Up next widget: the private .ics address your calendar gives out (Google: Settings → your calendar → Secret address in iCal format). It stays on this PC and is read every 15 minutes.", 200.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.calendar_url, "https://…/basic.ics", &pal);
                }
                if let Some(r) = rows.row(ui, "Ping", "What the Ping widget times: a name or address, with :port for a game server. Empty uses Cloudflare (one.one.one.one).", 200.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.ping_to, "one.one.one.one", &pal);
                }
                if let Some(r) = rows.row(ui, "Prices", "Up to three symbols for the Prices widget: stocks (AAPL), coins (BTC), currency pairs (EURUSD) or indices (^GSPC). Add a price to be told when it is crossed: BTC>70000 or AAPL<180. Read from Yahoo Finance every two minutes while the widget shows, or always when there is an alert.", 200.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.tickers, "AAPL, BTC, EURUSD", &pal);
                }
                if let Some(r) = rows.row(ui, "Currencies", "Up to three pairs for the Currency rates widget, like \"USD EUR, EUR VND\". Rates come from open.er-api.com once a day; nothing about you is sent.", 200.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.currencies, "USD EUR", &pal);
                }
                if let Some(r) = rows.row(ui, "Photos folder", "Where the Photos widget finds pictures, subfolders included. Empty uses your Pictures folder; nothing leaves this PC.", 200.0, 26.0) {
                    changed |= text_field(ui, r, &mut self.store.settings.photos_folder, "Pictures", &pal);
                }
                rows.section(ui, "Time");
                if let Some(r) = rows.row(ui, "Time format", "System follows Windows' region settings. Every clock Brim shows follows this: the island, widgets, the day clock and reminders.", 240.0, 30.0) {
                    let sel = Some(self.store.settings.time_format.min(2) as usize);
                    if let Some(i) = ui::segmented(ui, r, &["System", "12-hour", "24-hour"], sel, "time-format", &pal) {
                        self.store.settings.time_format = i as u8;
                        changed = true;
                    }
                }
                for n in 0..3 {
                    let (title, desc) = match n {
                        0 => (
                            "World clock",
                            "A city the Clock widget shows under your own time.",
                        ),
                        1 => (
                            "Second city",
                            "With two or three cities the Clock widget lists them beside your time.",
                        ),
                        _ => ("Third city", ""),
                    };
                    if n > self.store.settings.world_cities.len() {
                        break; // fill them in order
                    }
                    if let Some(r) = rows.row(ui, title, desc, 200.0, 26.0) {
                        let cur = self.store.settings.world_cities.get(n).cloned();
                        let mut pick = cur.clone();
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                        egui::ComboBox::from_id_salt(("city", n))
                            .selected_text(
                                cur.clone()
                                    .unwrap_or_else(|| crate::i18n::tr("None").into()),
                            )
                            .width(r.width())
                            .show_ui(&mut child, |ui| {
                                ui.selectable_value(&mut pick, None, crate::i18n::tr("None"));
                                for (city, _) in crate::tabs::tiles::CITIES {
                                    ui.selectable_value(&mut pick, Some(city.to_string()), city);
                                }
                            });
                        if pick != cur {
                            let list = &mut self.store.settings.world_cities;
                            match pick {
                                Some(c) if n < list.len() => list[n] = c,
                                Some(c) => list.push(c),
                                None => {
                                    list.remove(n);
                                }
                            }
                            changed = true;
                        }
                    }
                }
                if let Some(r) = rows.row(ui, "CPU and GPU temperature", "Shown on System stats when the PC reports them: the CPU from Windows' thermal zones, the GPU from NVIDIA's driver.", 160.0, 30.0) {
                    if let Some(i) = ui::segmented(ui, r, &["°C", "°F"], Some(self.store.settings.temp_f as usize), "temp-unit", &pal) {
                        self.store.settings.temp_f = i == 1;
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Network speed", "Megabytes a second, as downloads show it, or megabits, as speed tests and internet plans do.", 160.0, 30.0) {
                    let sel = Some(self.store.settings.net_bits as usize);
                    if let Some(i) = ui::segmented(ui, r, &["MB/s", "Mbps"], sel, "net-units", &pal) {
                        self.store.settings.net_bits = i == 1;
                        changed = true;
                    }
                }
                rows.section(ui, "Reminders");
                if let Some(r) = rows.row(ui, "Remind me", "What and when in one line: \"20m milk\", \"19:30 call mum\", \"tomorrow 9:00 stand-up\". Without a time it's set for an hour from now. Press Enter.", 230.0, 26.0) {
                    let mut draft = std::mem::take(&mut self.reminder_draft);
                    let edited = text_field(ui, r, &mut draft, "20m milk", &pal);
                    let _ = edited;
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !draft.trim().is_empty() && self.add_reminder(&draft) {
                        draft.clear();
                    }
                    self.reminder_draft = draft;
                }
                if let Some(r) = rows.row(ui, "Reminder sound", "When one goes off the island shows it with Snooze and Done. Until answered, it chimes every 15 seconds for up to a minute.", 270.0, 30.0) {
                    use crate::store::ReminderSound;
                    const ALL: [ReminderSound; 3] = [ReminderSound::UntilAnswered, ReminderSound::Once, ReminderSound::Off];
                    let sel = ALL.iter().position(|x| *x == self.store.settings.reminder_sound);
                    if let Some(i) = ui::segmented(ui, r, &["Until answered", "Once", "Off"], sel, "rem-sound", &pal) {
                        self.store.settings.reminder_sound = ALL[i];
                        changed = true;
                        if ALL[i] != ReminderSound::Off {
                            sys::chime(); // a sample
                        }
                    }
                }
                rows.section(ui, "Weather");
                if let Some(r) = rows.row(ui, "Weather look", "Minimal sits on the tile like the others; Colourful paints the tile in the sky's colours.", 200.0, 30.0) {
                    if let Some(i) = ui::segmented(ui, r, &["Minimal", "Colourful"], Some(self.store.settings.weather_colourful as usize), "weather-look", &pal) {
                        self.store.settings.weather_colourful = i == 1;
                        changed = true;
                    }
                }
                let place = self
                    .store
                    .settings
                    .weather_place
                    .as_ref()
                    .map_or(crate::i18n::tr("No place yet").to_string(), |p| {
                        p.name.clone()
                    });
                if let Some(r) = rows.row(
                    ui,
                    "Place",
                    &crate::i18n::trf(
                        "{}. Forecasts come from Open-Meteo; only the place leaves this PC.",
                        &[&(place)],
                    ),
                    150.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "locate",
                    Some(Icon::Globe),
                    "Use my location",
                    pal.tile,
                    pal.tile_hover,
                    pal.text,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
                {
                    let _ = self.weather_tx.send(WeatherCmd::Locate);
                }
                if rows.matches("search for a city place", "") {
                    self.city_search(ui, &pal);
                }
                if let Some(r) = rows.row(
                    ui,
                    "Fahrenheit",
                    "Show temperatures in °F instead of °C.",
                    46.0,
                    26.0,
                ) && ui::switch(
                    ui,
                    r,
                    &mut self.store.settings.fahrenheit,
                    "fahrenheit",
                    &pal,
                ) {
                    if let Some(p) = &self.store.settings.weather_place {
                        let _ = self.weather_tx.send(WeatherCmd::Refresh(
                            p.clone(),
                            self.store.settings.fahrenheit,
                        ));
                    }
                    changed = true;
                }
                rows.section(ui, "Focus timer");
                if let Some(r) = rows.row(
                    ui,
                    "Focus length",
                    "Minutes of work per round.",
                    230.0,
                    26.0,
                ) {
                    let v = self.store.settings.focus_minutes as f32;
                    if let Some(v) = slider_value(ui, r, v, 5.0, 90.0, "focus-len", &pal, |v| {
                        crate::i18n::trf("{} min", &[&(format!("{:.0}", v))])
                    }) {
                        self.store.settings.focus_minutes = v.round() as u32;
                        if self.focus.phase == crate::FocusPhase::Idle {
                            self.focus.total =
                                Duration::from_secs(self.store.settings.focus_minutes as u64 * 60);
                        }
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Break length",
                    "Minutes of rest after each round.",
                    230.0,
                    26.0,
                ) {
                    let v = self.store.settings.break_minutes as f32;
                    changed |= slider_value(ui, r, v, 1.0, 30.0, "break-len", &pal, |v| {
                        crate::i18n::trf("{} min", &[&(format!("{:.0}", v))])
                    })
                    .map(|v| self.store.settings.break_minutes = v.round() as u32)
                    .is_some();
                }
            }
            Page::Taskbar => {
                rows.section(ui, "Brim's taskbar");
                if let Some(r) = rows.row(ui, "Brim's taskbar", "A notch along the bottom of the main screen in place of Windows' taskbar, in the island's look: Start, your pinned and open apps, and the clock. Right-click an app to pin it. Windows' taskbar comes back as it was when you turn this off or quit Brim.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.brim_taskbar, "brim-taskbar", &pal);
                }
                if let Some(r) = rows.row(ui, "Bar style", "Notch hangs from the bottom edge, the way the island hangs from the top. Pill floats just above the edge, rounded like the resting island.", 140.0, 26.0) {
                    let sel = self.store.settings.bar_style.min(1) as usize;
                    if let Some(i) = ui::segmented(ui, r, &["Notch", "Pill"], Some(sel), "bar-style", &pal) {
                        self.store.settings.bar_style = i as u8;
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "Position", "Along the bottom of the screen, or down its left or right side. On the island's side, the island moves to the top so the two never meet.", 180.0, 26.0) {
                    let sel = self.store.settings.bar_position.min(2) as usize;
                    if let Some(i) = ui::segmented(ui, r, &["Bottom", "Left", "Right"], Some(sel), "bar-position", &pal) {
                        self.store.settings.bar_position = i as u8;
                        changed = true;
                    }
                }
                if let Some(r) = rows.row(ui, "On every screen", "A taskbar along the bottom of each screen, with Start, your apps, the song, the timer, quick settings and the clock.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.bar_every_screen, "bar-every-screen", &pal);
                }
                if let Some(r) = rows.row(ui, "Each screen's own apps", "Each taskbar shows the apps open on its own screen, with your pins on all of them, and an app started from one opens on its screen. Off, every taskbar shows every app.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.bar_own_apps, "bar-own-apps", &pal);
                }
                if let Some(r) = rows.row(ui, "Hide over maximized windows", "Maximized and full-screen windows get the whole screen, and Brim's taskbar steps aside while one is in front. Push the pointer to the bottom edge to bring it back. Off, windows stop above the taskbar.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.bar_hide_max, "bar-hide-max", &pal);
                }
                if let Some(r) = rows.row(ui, "Window previews", "Rest the pointer on an app to see each of its windows, live, with its title. Click one to bring it forward, or its X to close it. Clicking an app with several windows shows them to choose from. Off, a label names the app and a click goes to its next window.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.bar_previews, "bar-previews", &pal);
                }
                if let Some(r) = rows.row(ui, "Brim's Start", "The Start button and the Windows key open Brim's own Start, in the island's look: pinned apps, every app, search and power. Right-click an app to pin it. Off, Windows' Start opens as usual.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.brim_start, "brim-start", &pal);
                }
                if let Some(r) = rows.row(ui, "Windows key + number", "Win+1 to Win+9, and Win+0, bring forward the app at that place on Brim's taskbar, as on Windows' own. Turn it off if another program uses those keys; they then go to Windows or to that program.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.win_numbers, "win-numbers", &pal);
                }
                if let Some(r) = rows.row(ui, "Dock effect", "Icons grow as the pointer passes over them and push their neighbours aside.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.dock_effect, "dock-effect", &pal);
                }
                if let Some(r) = rows.row(ui, "Dock size", "How big the icon right under the pointer gets.", 230.0, 26.0) {
                    let v = self.store.settings.dock_size as f32;
                    changed |= slider_value(ui, r, v, 110.0, 160.0, "dock-size", &pal, |v| format!("{:.0}%", v)).map(|v| self.store.settings.dock_size = v.round() as u32).is_some();
                }
                rows.section(ui, "Alt+Tab");
                if let Some(r) = rows.row(ui, "Brim's Alt+Tab", "Alt+Tab shows your windows in the style below, the chosen one in front. Tab or the arrows move on, let go of Alt to switch, Esc stays where you are, or click a window. Off, Windows' own switcher.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.alttab_on, "alttab", &pal);
                }
                if let Some(r) = rows.row(ui, "Style", "Ring turns your windows round a circle. Fan spreads them like a hand of cards. Flip 3D stacks them, tilted, and flips through.", 220.0, 30.0) {
                    let sel = self.store.settings.alttab_style.min(2) as usize;
                    if let Some(i) = ui::segmented(ui, r, &["Ring", "Fan", "Flip 3D"], Some(sel), "alttab-style", &pal) {
                        self.store.settings.alttab_style = i as u8;
                        changed = true;
                    }
                }
                rows.section(ui, "System tray");
                if let Some(r) = rows.row(ui, "Show every tray icon", "Every tray icon sits on Brim's taskbar, with none kept behind the arrow.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.bar_tray_all, "bar-tray-all", &pal);
                }
                if let Some(r) = rows.row(ui, "Choose which icons show", "Windows picks the icons beside the clock: turn them on or off under Other system tray icons in its taskbar settings.", 170.0, 28.0)
                    && ui::button(ui, r, "tray-settings", None, "Open Windows settings", pal.chip, pal.tile_hover, pal.text, theme::medium(11.5), 14.0).clicked()
                {
                    sys::open("ms-settings:taskbar");
                }
                rows.section(ui, "Windows' taskbar");
                if let Some(r) = rows.row(ui, "Hide the taskbar", "Takes Windows' taskbar off every screen, so windows get the full height. The Windows key still opens Start, and the gear on the open island opens these settings. It comes back as it was when you turn this off or quit Brim.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.hide_taskbar, "hide-taskbar", &pal);
                }
                if let Some(r) = rows.row(ui, "Auto-hide it while the island is on a side", "With the island on the left or right, the taskbar tucks away until you push the pointer to the bottom edge.", 46.0, 26.0) {
                    changed |= ui::switch(ui, r, &mut self.store.settings.taskbar_autohide_side, "side-autohide", &pal);
                }
            }
            Page::Keys => {
                rows.section(ui, "Shortcuts");
                let taken = self
                    .tray
                    .as_ref()
                    .map(|t| t.taken.clone())
                    .unwrap_or_default();
                let mut rebind = false;
                for (i, (_, what, _)) in tray::KEYS.iter().enumerate() {
                    let recording = self.key_recording == Some(i);
                    let desc = if recording {
                        "Press the new keys, with Ctrl or Alt. Esc cancels, Backspace clears it."
                    } else if self.store.settings.hotkeys[i].is_empty() {
                        "Not set. Click to give it a shortcut."
                    } else if taken.contains(&i) {
                        "Another app already uses this shortcut. Click it to pick another."
                    } else {
                        "Click the keys to change them."
                    };
                    if let Some(r) = rows.row(ui, crate::i18n::tr(what), desc, 230.0, 26.0) {
                        if recording {
                            key_caps(ui, r, "…", &pal);
                            if let Some(keys) = pressed_shortcut(ui) {
                                let esc = keys == "Esc";
                                if keys == "Backspace" {
                                    self.store.settings.hotkeys[i].clear();
                                    rebind = true;
                                } else if !esc && tray::parse(&keys).is_some() {
                                    self.store.settings.hotkeys[i] = keys;
                                    rebind = true;
                                }
                                if esc || rebind {
                                    self.key_recording = None;
                                }
                            }
                        } else {
                            let keys = &self.store.settings.hotkeys[i];
                            key_caps(
                                ui,
                                r,
                                if keys.is_empty() {
                                    crate::i18n::tr("Not set")
                                } else {
                                    keys
                                },
                                &pal,
                            );
                            if ui::hit(ui, r, ("key", i)).clicked() {
                                self.key_recording = Some(i);
                            }
                        }
                    }
                }
                if let Some(r) = rows.row(
                    ui,
                    "Reset shortcuts",
                    "Put every shortcut back to how Brim came.",
                    80.0,
                    26.0,
                ) && ui::chip(ui, r, "Reset", false, &pal).clicked()
                {
                    self.store.settings.hotkeys =
                        tray::KEYS.iter().map(|k| k.0.to_string()).collect();
                    rebind = true;
                }
                if rebind {
                    if let Some(t) = self.tray.as_mut() {
                        t.rebind(&self.store.settings.hotkeys);
                    }
                    changed = true;
                }
            }
            Page::About => {
                if rows.query.is_empty() {
                    ui.add_space(20.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 84.0), Sense::hover());
                    let logo = logo_texture(&ctx);
                    egui::Image::new((logo.id(), Vec2::splat(64.0))).paint_at(
                        ui,
                        Rect::from_min_size(r.min + Vec2::new(0.0, 6.0), Vec2::splat(64.0)),
                    );
                    let p = ui.painter();
                    p.text(
                        r.min + Vec2::new(82.0, 18.0),
                        Align2::LEFT_TOP,
                        "Brim",
                        theme::bold(22.0),
                        pal.icon_on,
                    );
                    p.text(
                        r.min + Vec2::new(82.0, 48.0),
                        Align2::LEFT_TOP,
                        crate::i18n::trf("Version {}", &[&(env!("CARGO_PKG_VERSION"))]),
                        theme::mono(11.5),
                        pal.dim,
                    );
                    let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 60.0), Sense::hover());
                    let g = ui::para(
                        ui.painter(),
                        crate::i18n::tr(
                            "A hover island for the edge of a Windows screen: music, the web, notifications, files, clipboard, widgets, quick controls, a launcher and call checks. Written in Rust.",
                        ),
                        theme::sans(12.5),
                        pal.text,
                        COL_W,
                        4,
                    );
                    ui.painter().galley(r.min, g, pal.text);
                }
                rows.section(ui, "Brim");
                if let Some(r) = rows.row(
                    ui,
                    "Quit Brim",
                    "Close the island until you start Brim again.",
                    90.0,
                    30.0,
                ) && ui::button(
                    ui,
                    r,
                    "quit",
                    None,
                    "Quit",
                    mix(pal.tile, theme::kind::RED, 0.3),
                    mix(pal.tile, theme::kind::RED, 0.45),
                    pal.icon_on,
                    theme::semibold(12.0),
                    15.0,
                )
                .clicked()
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
        p.rect_stroke(
            r,
            17.0,
            Stroke::new(1.0, mix(pal.rim, pal.body, 0.3)),
            StrokeKind::Inside,
        );
        icons::at(
            &p,
            Icon::Search,
            r.left_center() + Vec2::new(18.0, 0.0),
            13.0,
            pal.dim,
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
            r.min + Vec2::new(34.0, 7.0),
            r.max - Vec2::new(12.0, 6.0),
        )));
        let resp = child.add(
            egui::TextEdit::singleline(&mut self.city_query)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(crate::i18n::tr("Search for a city")).color(pal.dim))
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
                    let _ = self
                        .weather_tx
                        .send(WeatherCmd::Search(self.city_query.trim().to_string()));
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
            ui.painter().text(
                r.left_center() + Vec2::new(12.0, 0.0),
                Align2::LEFT_CENTER,
                &place.name,
                theme::medium(13.0),
                pal.text,
            );
            if h.clicked() {
                picked = Some(place.clone());
            }
        }
        if busy {
            let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 24.0), Sense::hover());
            ui.painter().text(
                r.left_center() + Vec2::new(12.0, 0.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Searching…"),
                theme::sans(12.0),
                pal.dim,
            );
        } else if let Some(e) = error
            && !self.city_query.is_empty()
        {
            let (r, _) = ui.allocate_exact_size(Vec2::new(COL_W, 24.0), Sense::hover());
            ui::text(
                ui.painter(),
                r.left_center() + Vec2::new(12.0, 0.0),
                Align2::LEFT_CENTER,
                &e,
                theme::sans(12.0),
                theme::kind::RED,
                COL_W - 20.0,
            );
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
        let card = Rect::from_min_size(
            Pos2::new(r.right() - 412.0, r.top() + 12.0),
            Vec2::new(400.0, 166.0),
        );
        p.rect_filled(card, theme::CARD_RADIUS, pal.body);
        p.rect_stroke(
            card,
            theme::CARD_RADIUS,
            Stroke::new(1.0, pal.rim),
            StrokeKind::Inside,
        );
        if pal.ambience != theme::Ambience::None {
            ui::ambience(&p, pal.ambience, card, theme::CARD_RADIUS, t, 1.0);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        let tabs: Vec<Tab> = Tab::ALL
            .into_iter()
            .filter(|x| self.store.settings.panel_on(*x))
            .collect();
        let n = tabs.len() as f32;
        let start = card.center().x - ((n - 1.0) * theme::TAB_STEP + 33.0) / 2.0;
        for (i, tab) in tabs.iter().enumerate() {
            let c = Pos2::new(
                start + i as f32 * theme::TAB_STEP,
                card.top() + theme::TAB_ROW_Y,
            );
            icons::at(
                &p,
                island::tab_icon(*tab),
                c,
                14.0,
                if i == 0 { pal.icon_on } else { pal.icon_off },
            );
            if i == 0 {
                p.circle_filled(c + Vec2::new(0.0, 10.5), 1.5, pal.accent);
            }
        }
        let gear = Pos2::new(
            start + (n - 1.0) * theme::TAB_STEP + 33.0,
            card.top() + theme::TAB_ROW_Y,
        );
        icons::at(&p, Icon::Gear, gear, 13.0, pal.icon_off);
        let art = Rect::from_min_size(card.min + Vec2::new(26.0, 36.0), Vec2::splat(64.0));
        p.rect_filled(art, 8.0, mix(pal.accent, Color32::BLACK, 0.35));
        icons::at(&p, Icon::Music, art.center(), 26.0, pal.accent);
        p.text(
            card.min + Vec2::new(111.0, 53.0),
            Align2::LEFT_CENTER,
            "Evening Static",
            theme::bold(15.0),
            pal.icon_on,
        );
        p.text(
            card.min + Vec2::new(111.0, 74.0),
            Align2::LEFT_CENTER,
            "The Night Shifts",
            theme::medium(12.5),
            fade(pal.text, 0.8),
        );
        icons::at(
            &p,
            Icon::Prev,
            card.min + Vec2::new(270.0, 67.0),
            15.0,
            pal.icon_on,
        );
        icons::at(
            &p,
            Icon::Pause,
            card.min + Vec2::new(317.0, 67.0),
            22.0,
            pal.icon_on,
        );
        icons::at(
            &p,
            Icon::Next,
            card.min + Vec2::new(363.0, 67.0),
            15.0,
            pal.icon_on,
        );
        let bar = Rect::from_min_max(
            card.min + Vec2::new(20.0, 117.0),
            card.min + Vec2::new(378.0, 131.0),
        );
        let style = ui::Bar {
            style: self.store.settings.progress,
            ink: pal.icon_on,
            title: "Evening Static",
            play: 1.0,
            t,
            accent: pal.accent,
            paper: pal.icon_on,
        };
        let _ = ui::progress(ui, bar, 0.32, &style);
        p.text(
            card.min + Vec2::new(21.0, 148.0),
            Align2::LEFT_CENTER,
            "1:05",
            theme::mono(11.5),
            pal.text,
        );
        p.text(
            card.min + Vec2::new(378.0, 148.0),
            Align2::RIGHT_CENTER,
            "-2:28",
            theme::mono(11.5),
            pal.text,
        );
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        p.text(
            Pos2::new(r.left() + 14.0, r.bottom() - 16.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Preview. Changes apply to the island right away."),
            theme::sans(11.5),
            Color32::from_white_alpha(200),
        );
    }
}

/// A slider with its value written to the right. Returns the new value while it moves.
#[allow(clippy::too_many_arguments)]
fn slider_value(
    ui: &Ui,
    r: Rect,
    v: f32,
    lo: f32,
    hi: f32,
    id: &str,
    pal: &Palette,
    fmt: impl Fn(f32) -> String,
) -> Option<f32> {
    let track = Rect::from_min_max(
        r.min + Vec2::new(8.0, 0.0),
        Pos2::new(r.right() - 64.0, r.bottom()),
    );
    let out = ui::slider(ui, track, (v - lo) / (hi - lo), id, pal, pal.accent)
        .map(|f| lo + f * (hi - lo));
    ui.painter().text(
        Pos2::new(r.right(), r.center().y),
        Align2::RIGHT_CENTER,
        fmt(out.unwrap_or(v)),
        theme::mono(12.0),
        pal.text,
    );
    out
}

/// A surface choice: a little island in that surface, its name underneath.
fn surface_swatch(ui: &Ui, cell: Rect, s: Surface, on: bool, pal: &Palette) -> bool {
    let h = ui::hit(ui, cell, ("surface", s.label()));
    let sp = Palette::new(s, Accent::SakuraPink);
    let p = ui.painter();
    let swatch = Rect::from_min_size(cell.min, Vec2::new(cell.width(), 38.0));
    p.rect_filled(swatch, 10.0, sp.body);
    if sp.glass {
        // See-through: hint at a blurred, colourful screen behind the glass.
        let clip = p.with_clip_rect(swatch.shrink(1.0));
        clip.circle_filled(
            swatch.left_top() + Vec2::new(16.0, 30.0),
            20.0,
            Color32::from_rgba_unmultiplied(90, 140, 255, 70),
        );
        clip.circle_filled(
            swatch.right_top() + Vec2::new(-14.0, 6.0),
            18.0,
            Color32::from_rgba_unmultiplied(255, 150, 200, 70),
        );
        clip.add(ui::vertical_fade(
            swatch,
            10.0,
            Color32::from_white_alpha(28),
        ));
    }
    p.rect_stroke(
        swatch,
        10.0,
        Stroke::new(
            if on { 2.0 } else { 1.0 },
            if on {
                pal.accent
            } else if h.hovered() {
                pal.dim
            } else {
                sp.rim
            },
        ),
        StrokeKind::Inside,
    );
    p.rect_filled(
        Rect::from_center_size(swatch.center(), Vec2::new(30.0, 9.0)),
        4.5,
        sp.icon_off,
    );
    p.text(
        Pos2::new(cell.center().x, cell.bottom() - 7.0),
        Align2::CENTER_CENTER,
        crate::i18n::tr(s.label()),
        theme::medium(11.5),
        if on { pal.icon_on } else { pal.dim },
    );
    h.clicked()
}

/// "Ctrl + Alt + N" drawn as key caps, right-aligned in `r`.
/// A one-line text box in a settings row. True when the text changed.
fn text_field(ui: &mut Ui, r: Rect, text: &mut String, hint: &str, pal: &Palette) -> bool {
    ui.painter().rect_filled(r, 8.0, pal.tile);
    ui.painter()
        .rect_stroke(r, 8.0, Stroke::new(1.0, pal.divider), StrokeKind::Inside);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(8.0, 4.0))));
    child
        .add(
            egui::TextEdit::singleline(text)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(crate::i18n::tr(hint)).color(pal.dim))
                .font(theme::sans(12.0))
                .text_color(pal.text)
                .desired_width(r.width() - 16.0),
        )
        .changed()
}

/// The shortcut just pressed in this window, as "Ctrl + Alt + N", or "Esc".
fn pressed_shortcut(ui: &Ui) -> Option<String> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if *key == egui::Key::Escape {
                    return Some("Esc".to_string());
                }
                let mut parts = Vec::new();
                if modifiers.ctrl {
                    parts.push("Ctrl");
                }
                if modifiers.alt {
                    parts.push("Alt");
                }
                if modifiers.shift {
                    parts.push("Shift");
                }
                parts.push(key.name());
                Some(parts.join(" + "))
            }
            _ => None,
        })
    })
}

fn key_caps(ui: &Ui, r: Rect, keys: &str, pal: &Palette) {
    let p = ui.painter();
    let parts: Vec<&str> = keys.split(" + ").collect();
    let widths: Vec<f32> = parts
        .iter()
        .map(|k| ui::text_width(p, k, theme::mono(11.5)) + 16.0)
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + (parts.len() as f32 - 1.0) * 6.0;
    let mut x = r.right() - total;
    for (k, w) in parts.iter().zip(widths) {
        let cap = Rect::from_min_size(Pos2::new(x, r.center().y - 12.0), Vec2::new(w, 24.0));
        p.rect_filled(cap, 6.0, pal.tile);
        p.rect_stroke(cap, 6.0, Stroke::new(1.0, pal.divider), StrokeKind::Inside);
        p.text(
            cap.center(),
            Align2::CENTER_CENTER,
            *k,
            theme::mono(11.5),
            pal.text,
        );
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
