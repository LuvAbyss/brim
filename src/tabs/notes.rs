//! Notifications: everything the island has announced (mirrored Windows
//! notifications, saved screenshots and recordings, the focus timer), newest
//! first. Click one to open it.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Ui, UiBuilder, Vec2};

use super::{age, at, empty_state};
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::notify::NotifyCmd;
use crate::store::{LogItem, LogKind};
use crate::theme::{self, Palette, fade, mix};
use crate::{Brim, sys, ui};

impl Brim {
    pub(crate) fn notes_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        if self.store.log.is_empty() {
            empty_state(
                ui,
                card,
                98.0,
                Icon::Bell,
                crate::i18n::tr("Nothing yet"),
                crate::i18n::tr("Notifications and things Brim saves show up here."),
                pal,
            );
            return;
        }
        let p = ui.painter().clone();
        p.text(
            at(card, 22.0, 38.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Recent"),
            theme::semibold(12.5),
            pal.text,
        );
        let clear = Rect::from_center_size(at(card, 360.0, 38.0), Vec2::new(44.0, 20.0));
        let r = ui::hit(ui, clear, "clear-log");
        p.text(
            clear.center(),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Clear"),
            theme::medium(11.5),
            if r.hovered() { pal.text } else { pal.dim },
        );
        if r.clicked() {
            self.store.log.clear();
            let _ = self.notify_tx.send(NotifyCmd::ClearAll);
            self.store.save();
            return;
        }

        let list = Rect::from_min_max(at(card, 14.0, 52.0), at(card, 386.0, card.height() - 12.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(list));
        child.set_clip_rect(list.intersect(ui.clip_rect()));
        let (mut open, mut remove) = (None, None);
        egui::ScrollArea::vertical()
            .id_salt("log")
            .auto_shrink(false)
            .show(&mut child, |ui| {
                for (i, item) in self.store.log.clone().iter().enumerate() {
                    let (row, resp) = ui.allocate_exact_size(
                        Vec2::new(list.width() - 4.0, 46.0),
                        egui::Sense::click(),
                    );
                    let p = ui.painter().clone();
                    let hovered = resp.hovered() || ui.rect_contains_pointer(row);
                    p.rect_filled(row, 12.0, if hovered { pal.tile_hover } else { pal.tile });
                    let icon = Rect::from_min_size(
                        Pos2::new(row.left() + 9.0, row.center().y - 14.0),
                        Vec2::splat(28.0),
                    );
                    self.log_icon(ui, item, icon, pal);
                    let x = icon.right() + 10.0;
                    let w = row.right() - x - 30.0;
                    let when = if self.store.settings.clock_times {
                        // The local time of day it came in.
                        let local = item.at as i64 + crate::tabs::tiles::utc_offset_minutes() * 60;
                        let m = local.rem_euclid(86_400) / 60;
                        crate::sys::clock_text((m / 60) as u16, (m % 60) as u16)
                    } else {
                        age(item.at)
                    };
                    let meta = format!("{}  ·  {}", item.app, when);
                    ui::text(
                        &p,
                        Pos2::new(x, row.top() + 7.0),
                        Align2::LEFT_TOP,
                        &meta,
                        theme::medium(10.5),
                        pal.dim,
                        w,
                    );
                    ui::text(
                        &p,
                        Pos2::new(x, row.top() + 19.0),
                        Align2::LEFT_TOP,
                        &item.title,
                        theme::semibold(12.0),
                        pal.text,
                        w,
                    );
                    if !item.body.is_empty() {
                        let tw = ui::text_width(&p, &item.title, theme::semibold(12.0)).min(w);
                        let body = item.body.replace('\n', " ");
                        ui::text(
                            &p,
                            Pos2::new(x + tw + 6.0, row.top() + 19.0),
                            Align2::LEFT_TOP,
                            &body,
                            theme::sans(11.5),
                            pal.dim,
                            w - tw - 6.0,
                        );
                    }
                    if hovered {
                        let xr = ui::icon_button(
                            ui,
                            Pos2::new(row.right() - 16.0, row.top() + 14.0),
                            20.0,
                            Icon::X,
                            11.0,
                            pal.dim,
                            None,
                            pal.chip,
                        );
                        if xr.clicked() {
                            remove = Some(i);
                        } else if resp.clicked() {
                            open = Some(i);
                        }
                    } else if resp.clicked() {
                        open = Some(i);
                    }
                    ui.add_space(4.0);
                }
            });
        if let Some(i) = remove {
            let item = self.store.log.remove(i);
            if let Some(id) = item.note_id {
                let _ = self.notify_tx.send(NotifyCmd::Dismiss(id));
            }
            self.store.save();
        } else if let Some(i) = open {
            let item = self.store.log[i].clone();
            self.open_log_item(&item);
            self.close();
        }
    }

    /// The picture for a log entry: the app's own icon, or Brim's glyph for what it saved.
    pub(crate) fn log_icon(&mut self, ui: &Ui, item: &LogItem, rect: Rect, pal: &Palette) {
        let p = ui.painter();
        let (glyph, tint) = match item.kind {
            LogKind::Notification => {
                if !item.aumid.is_empty() {
                    let path = sys::app_icon_path(&item.aumid);
                    if let Some(tex) =
                        self.images
                            .get(ui.ctx(), &format!("app:{}", item.aumid), || {
                                Source::Shell(path, 64)
                            })
                    {
                        ui::image_fill(ui, &tex, rect, rect.width() * 0.22, Color32::WHITE);
                        return;
                    }
                }
                ui::letter_tile(p, rect, &item.app, rect.width() * 0.25);
                return;
            }
            LogKind::Screenshot => (Icon::Image, pal.accent),
            LogKind::Recording => (Icon::Record, theme::kind::RED),
            LogKind::Focus => (Icon::Timer, theme::kind::GREEN),
            LogKind::Phone => (Icon::Phone, theme::kind::LINK_FG),
            LogKind::Reminder => (Icon::Bell, theme::kind::BLUE),
        };
        p.rect_filled(rect, rect.width() * 0.28, mix(pal.tile, tint, 0.22));
        icons::at(
            p,
            glyph,
            rect.center(),
            rect.width() * 0.55,
            fade(tint, 0.95),
        );
    }
}
