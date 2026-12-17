//! Brim's own Start, in the island's look: pinned apps, every app, search and
//! power. Opened by the bar's Start button and the Windows key when it's on.

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, Vec2,
    ViewportBuilder, ViewportCommand, ViewportId,
};

use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::images::{Images, Source};
use crate::{Brim, sys, theme, ui};

pub const TITLE: &str = "Brim Start";
const W: f32 = 560.0;
const H: f32 = 620.0;
const PAD: f32 = 20.0;
const COLS: usize = 6;
const CELL_H: f32 = 84.0;
const ROW_H: f32 = 40.0;

/// Apps whose name holds every word of the query, case ignored; names that
/// start with the query come first.
fn matches<'a>(apps: &'a [(String, String)], query: &str) -> Vec<&'a (String, String)> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut out: Vec<_> = apps
        .iter()
        .filter(|(n, _)| {
            let n = n.to_lowercase();
            words.iter().all(|w| n.contains(w))
        })
        .collect();
    out.sort_by_key(|(n, _)| !n.to_lowercase().starts_with(&q));
    out
}

fn target(id: &str) -> String {
    format!("shell:AppsFolder\\{id}")
}

fn app_icon(images: &mut Images, ui: &egui::Ui, rect: Rect, name: &str, id: &str) {
    let t = target(id);
    match images.get(ui.ctx(), &format!("start:{id}"), || Source::Shell(t, 64)) {
        Some(tex) => egui::Image::new((tex.id(), rect.size())).paint_at(ui, rect),
        None => ui::letter_tile(ui.painter(), rect, name, rect.width() / 4.0),
    }
}

/// Lock, sleep, restart or shut down.
fn power(what: usize) {
    use std::os::windows::process::CommandExt;
    unsafe {
        match what {
            0 => {
                let _ = windows::Win32::System::Shutdown::LockWorkStation();
            }
            1 => {
                let _ = windows::Win32::System::Power::SetSuspendState(0, 0, 0);
            }
            _ => {
                let how = if what == 2 { "/r" } else { "/s" };
                let _ = std::process::Command::new("shutdown.exe")
                    .args([how, "/t", "0"])
                    .creation_flags(0x0800_0000) // no console window
                    .spawn();
            }
        }
    }
}

const POWER: [(&str, Option<Icon>); 4] = [
    ("Lock", Some(Icon::Lock)),
    ("Sleep", Some(Icon::Moon)),
    ("Restart", None),
    ("Shut down", Some(Icon::Power)),
];

impl Brim {
    /// The Start button or the Windows key: open Start, or close it if it's open.
    pub(crate) fn toggle_start(&mut self, ctx: &egui::Context) {
        if self.start_open {
            self.close_start();
            return;
        }
        // Clicking the Start button takes focus from Start first; that click only closes it.
        if self
            .start_closed
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
        {
            return;
        }
        self.start_open = true;
        self.start_opened = Some(Instant::now());
        self.start_focused = false;
        self.start_placed = false;
        self.start_query.clear();
        // Read the list each time, so newly installed apps show up.
        let (tx, rx) = channel();
        self.start_load = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(sys::all_apps());
            ctx.request_repaint();
        });
    }

    fn close_start(&mut self) {
        self.start_open = false;
        self.start_closed = Some(Instant::now());
    }

    pub(crate) fn start_menu(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.start_load
            && let Ok(apps) = rx.try_recv()
        {
            self.start_apps = apps;
            self.start_load = None;
            if std::env::var("BRIM_START").is_ok() && self.start_closed.is_none() {
                self.start_open = true;
            }
        }
        if !self.start_open {
            return;
        }
        let pal = self.pal();
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_inner_size(Vec2::new(W, H));
        // Where Start sits, in screen pixels: centred above the bar on the main screen.
        let ppp = ctx.pixels_per_point();
        let Some(m) = sys::monitors().first().copied() else {
            return;
        };
        let (w, h) = (W * ppp, H * ppp);
        let below = (crate::bar::H + crate::bar::LIFT + 12.0) * ppp / ctx.zoom_factor();
        let (x, y) = ((m[0] + m[2]) as f32 / 2.0 - w / 2.0, m[3] as f32 - h - below);
        // A click anywhere else closes it (the Start button's own click then only closes it).
        let outside = sys::cursor_pos().is_some_and(|(cx, cy)| {
            let (cx, cy) = (cx as f32, cy as f32);
            cx < x || cx > x + w || cy < y || cy > y + h
        });
        if sys::mouse_down() && outside {
            self.close_start();
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        let apps = std::mem::take(&mut self.start_apps);
        let pins = self.store.settings.start_pins.clone();
        let name_of = |id: &str| {
            apps.iter()
                .find(|(_, i)| i == id)
                .map_or_else(|| id.rsplit(['\\', '!']).next().unwrap_or(id).to_string(), |(n, _)| n.clone())
        };
        let mut launch: Option<String> = None;
        let mut pin: Option<String> = None;
        let mut pow: Option<usize> = None;
        let mut close = false;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("brim-start"), builder, |ui, _| {
            let ctx = ui.ctx().clone();
            if !self.start_placed {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(x, y) / ppp));
                if let Some(hw) = sys::own_window_titled(TITLE) {
                    sys::plain_window(hw);
                    crate::alttab::activate(hw.0 as isize); // so typing goes to the search
                    self.start_placed = true;
                }
            }
            // Switching to another window (Alt+Tab) closes it too, once it has settled.
            let focused = ctx.input(|i| i.viewport().focused).unwrap_or(false);
            if focused {
                self.start_focused = true;
            } else if self.start_focused
                && self.start_opened.is_some_and(|t| t.elapsed() > Duration::from_millis(500))
            {
                close = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }

            let p = ui.painter().clone();
            let full = ui.max_rect();
            p.rect_filled(full, theme::CARD_RADIUS, pal.body);
            p.rect_stroke(
                full,
                theme::CARD_RADIUS,
                Stroke::new(1.0, pal.rim),
                StrokeKind::Inside,
            );

            // Search.
            let sb = Rect::from_min_size(
                full.min + Vec2::splat(PAD),
                Vec2::new(full.width() - PAD * 2.0, 38.0),
            );
            p.rect_filled(sb, 19.0, pal.tile);
            icons::at(
                &p,
                Icon::Search,
                Pos2::new(sb.left() + 18.0, sb.center().y),
                14.0,
                pal.dim,
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
                Pos2::new(sb.left() + 34.0, sb.top() + 10.0),
                Pos2::new(sb.right() - 16.0, sb.bottom() - 6.0),
            )));
            let field = child.add(
                egui::TextEdit::singleline(&mut self.start_query)
                    .frame(egui::Frame::NONE)
                    .hint_text(RichText::new(tr("Search apps")).color(pal.dim))
                    .text_color(pal.text)
                    .font(theme::sans(13.5))
                    .desired_width(f32::INFINITY),
            );
            let enter = field.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
            if !field.has_focus() {
                field.request_focus(); // typing always goes to the search
            }
            let found = matches(&apps, &self.start_query);
            if enter && let Some((_, id)) = found.first() {
                launch = Some(id.clone());
            }

            // Power, along the bottom.
            let pr = full.bottom() - PAD - 30.0;
            p.hline(
                full.x_range().shrink(PAD),
                pr - 12.0,
                Stroke::new(1.0, pal.divider),
            );
            let mut x = full.right() - PAD;
            for (i, (label, icon)) in POWER.iter().enumerate().rev() {
                let tw = ui::text_width(&p, tr(label), theme::medium(11.5));
                let w = tw + 28.0 + if icon.is_some() { 20.0 } else { 0.0 };
                x -= w;
                let r = Rect::from_min_size(Pos2::new(x, pr), Vec2::new(w, 30.0));
                if ui::button(
                    ui,
                    r,
                    label,
                    *icon,
                    label,
                    pal.chip,
                    pal.tile_hover,
                    pal.chip_text,
                    theme::medium(11.5),
                    15.0,
                )
                .clicked()
                {
                    pow = Some(i);
                }
                x -= 6.0;
            }
            icons::at(
                &p,
                Icon::Power,
                Pos2::new(full.left() + PAD + 8.0, pr + 15.0),
                14.0,
                pal.dim,
            );
            p.text(
                Pos2::new(full.left() + PAD + 22.0, pr + 15.0),
                Align2::LEFT_CENTER,
                tr("Power"),
                theme::semibold(12.0),
                pal.dim,
            );

            // Pinned apps and every app; only the matches while searching.
            let list = Rect::from_min_max(
                Pos2::new(full.left() + PAD - 8.0, sb.bottom() + 14.0),
                Pos2::new(full.right() - PAD + 8.0, pr - 24.0),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(list));
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    let w = ui.available_width();
                    let heading = |ui: &mut egui::Ui, text: &str| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(r.left() + 8.0, r.center().y),
                            Align2::LEFT_CENTER,
                            tr(text),
                            theme::semibold(12.0),
                            pal.dim,
                        );
                    };
                    let note = |ui: &mut egui::Ui, text: &str| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(r.left() + 8.0, r.center().y),
                            Align2::LEFT_CENTER,
                            tr(text),
                            theme::sans(12.5),
                            pal.faint,
                        );
                    };
                    let searching = !self.start_query.trim().is_empty();
                    if !searching {
                        heading(ui, "Pinned");
                        if pins.is_empty() {
                            note(ui, "Right-click an app to pin it.");
                        }
                        let cw = w / COLS as f32;
                        for chunk in pins.chunks(COLS) {
                            let (row, _) =
                                ui.allocate_exact_size(Vec2::new(w, CELL_H), Sense::hover());
                            for (c, id) in chunk.iter().enumerate() {
                                let cell = Rect::from_min_size(
                                    Pos2::new(row.left() + cw * c as f32, row.top()),
                                    Vec2::new(cw, CELL_H),
                                )
                                .shrink(3.0);
                                let r = ui::hit(ui, cell, ("start-pin", id));
                                if r.hovered() {
                                    ui.painter().rect_filled(cell, 12.0, pal.tile_hover);
                                }
                                let name = name_of(id);
                                let icon = Rect::from_center_size(
                                    Pos2::new(cell.center().x, cell.top() + 26.0),
                                    Vec2::splat(32.0),
                                );
                                app_icon(&mut self.images, ui, icon, &name, id);
                                ui::text(
                                    ui.painter(),
                                    Pos2::new(cell.center().x, cell.bottom() - 16.0),
                                    Align2::CENTER_CENTER,
                                    &name,
                                    theme::sans(11.5),
                                    pal.text,
                                    cell.width() - 8.0,
                                );
                                let r = r.on_hover_text(&name);
                                if r.clicked() {
                                    launch = Some(id.clone());
                                } else if r.secondary_clicked() {
                                    pin = Some(id.clone());
                                }
                            }
                        }
                        ui.add_space(8.0);
                        heading(ui, "All apps");
                    }
                    if searching && found.is_empty() && self.start_load.is_none() {
                        note(ui, "No apps found");
                    }
                    if apps.is_empty() && self.start_load.is_some() {
                        note(ui, "Loading…");
                    }
                    for (name, id) in &found {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::click());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 10.0, pal.tile_hover);
                        }
                        let icon = Rect::from_center_size(
                            Pos2::new(r.left() + 22.0, r.center().y),
                            Vec2::splat(24.0),
                        );
                        app_icon(&mut self.images, ui, icon, name, id);
                        ui::text(
                            ui.painter(),
                            Pos2::new(r.left() + 46.0, r.center().y),
                            Align2::LEFT_CENTER,
                            name,
                            theme::sans(13.0),
                            pal.text,
                            w - 60.0,
                        );
                        if pins.contains(id) {
                            icons::at(
                                ui.painter(),
                                Icon::Pin,
                                Pos2::new(r.right() - 16.0, r.center().y),
                                12.0,
                                pal.dim,
                            );
                        }
                        if resp.clicked() {
                            launch = Some(id.clone());
                        } else if resp.secondary_clicked() {
                            pin = Some(id.clone());
                        }
                    }
                });
        });
        self.start_apps = apps;

        if let Some(id) = pin {
            let pins = &mut self.store.settings.start_pins;
            match pins.iter().position(|p| *p == id) {
                Some(i) => {
                    pins.remove(i);
                }
                None => pins.push(id),
            }
            self.store.save();
        }
        if let Some(id) = launch {
            sys::open(&target(&id));
            close = true;
        }
        if let Some(i) = pow {
            close = true;
            power(i);
        }
        if close {
            self.close_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_needs_every_word_and_puts_starts_first() {
        let apps: Vec<(String, String)> = ["Microsoft Edge", "Edge Dev Tools", "Notepad", "Paint"]
            .iter()
            .map(|n| (n.to_string(), n.to_string()))
            .collect();
        let names = |q: &str| -> Vec<String> { matches(&apps, q).iter().map(|a| a.0.clone()).collect() };
        assert_eq!(names("edge"), ["Edge Dev Tools", "Microsoft Edge"]);
        assert_eq!(names("ed mic"), ["Microsoft Edge"]);
        assert_eq!(names("zzz"), Vec::<String>::new());
        assert_eq!(names("  ").len(), 4);
    }
}
