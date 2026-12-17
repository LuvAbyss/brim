//! Launcher: screenshot, snip and screen recording, then six slots for the
//! apps, files or folders you open most.

use std::path::Path;

use eframe::egui::{self, Align2, Pos2, Rect, Stroke, Ui, Vec2};

use super::at;
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::theme::{self, Palette, kind, mix};
use crate::{Brim, Inbox, media::fmt_time, sys, ui};

impl Brim {
    pub(crate) fn launcher_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let chip = |x0: f32, x1: f32| Rect::from_min_max(at(card, x0, 27.0), at(card, x1, 61.0));
        let font = theme::semibold(12.0);
        if ui::button(
            ui,
            chip(15.0, 132.0),
            "shot",
            Some(Icon::Camera),
            crate::i18n::tr("Screenshot"),
            pal.tile,
            pal.tile_hover,
            pal.icon_on,
            font.clone(),
            10.0,
        )
        .clicked()
        {
            self.take_screenshot();
        }
        if ui::button(
            ui,
            chip(140.0, 257.0),
            "snip",
            Some(Icon::Scissors),
            crate::i18n::tr("Snip"),
            pal.tile,
            pal.tile_hover,
            pal.icon_on,
            font.clone(),
            10.0,
        )
        .clicked()
        {
            self.close();
            sys::open("ms-screenclip:");
        }
        let rec = chip(265.0, 382.0);
        let r = ui::hit(ui, rec, "record");
        let recording = self
            .recording
            .as_ref()
            .map(|r| r.started.elapsed().as_secs_f64());
        let fill = match (recording.is_some(), r.hovered()) {
            (true, h) => mix(pal.tile, kind::RED, if h { 0.42 } else { 0.32 }),
            (false, true) => pal.tile_hover,
            (false, false) => pal.tile,
        };
        p.rect_filled(rec, 10.0, fill);
        let label = match recording {
            Some(secs) => crate::i18n::trf("Stop  {}", &[&(fmt_time(secs))]),
            None => crate::i18n::tr("Record").into(),
        };
        let tw = ui::text_width(&p, &label, font.clone());
        let x = rec.center().x - (tw + 16.0) / 2.0;
        if recording.is_some() {
            p.rect_filled(
                Rect::from_center_size(Pos2::new(x + 4.0, rec.center().y), Vec2::splat(8.0)),
                1.5,
                kind::RED,
            );
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else {
            p.circle_filled(Pos2::new(x + 4.0, rec.center().y), 4.5, kind::RED);
        }
        p.text(
            Pos2::new(x + 16.0, rec.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            pal.icon_on,
        );
        if r.clicked() {
            self.toggle_recording();
        }

        // Six slots.
        let mut pick = None;
        let mut clear = None;
        for i in 0..6 {
            let c = at(card, [43.0, 105.0, 167.0, 230.0, 292.0, 354.0][i], 99.0);
            let slot = Rect::from_center_size(c, Vec2::splat(40.0));
            let r = ui::hit(ui, slot, ("slot", i));
            match self.store.settings.launcher[i].clone() {
                None => {
                    if r.hovered() {
                        p.rect_filled(slot, 10.0, pal.tile);
                    }
                    ui::dashed(
                        &p,
                        slot,
                        10.0,
                        Stroke::new(1.2, if r.hovered() { pal.dim } else { pal.faint }),
                    );
                    icons::at(&p, Icon::Plus, c, 15.0, pal.text);
                    p.text(
                        Pos2::new(c.x, card.top() + 133.0),
                        Align2::CENTER_CENTER,
                        crate::i18n::tr("Add"),
                        theme::medium(11.0),
                        pal.dim,
                    );
                    if r.on_hover_text(crate::i18n::tr("Choose an app, file or folder"))
                        .clicked()
                    {
                        pick = Some(i);
                    }
                }
                Some(path) => {
                    p.rect_filled(
                        slot,
                        10.0,
                        if r.hovered() {
                            pal.tile_hover
                        } else {
                            pal.tile
                        },
                    );
                    let icon = Rect::from_center_size(c, Vec2::splat(26.0));
                    match self.images.get(&ctx, &format!("slot:{path}"), || {
                        Source::Shell(path.clone(), 64)
                    }) {
                        Some(tex) => egui::Image::new((tex.id(), icon.size())).paint_at(ui, icon),
                        None => ui::letter_tile(&p, icon, &stem(&path), 6.0),
                    }
                    ui::text(
                        &p,
                        Pos2::new(c.x, card.top() + 133.0),
                        Align2::CENTER_CENTER,
                        &stem(&path),
                        theme::medium(11.0),
                        pal.text,
                        58.0,
                    );
                    if r.hovered() {
                        let x = ui::icon_button(
                            ui,
                            slot.right_top() + Vec2::new(-3.0, 3.0),
                            15.0,
                            Icon::X,
                            8.0,
                            pal.text,
                            Some(pal.chip),
                            pal.tile_hover,
                        );
                        if x.clicked() {
                            clear = Some(i);
                            continue;
                        }
                    }
                    if r.secondary_clicked() {
                        pick = Some(i);
                    } else if r
                        .on_hover_text(format!("{path}\nRight-click to change"))
                        .clicked()
                    {
                        sys::open(&path);
                        self.close();
                    }
                }
            }
        }
        if let Some(i) = clear {
            self.store.settings.launcher[i] = None;
            self.store.save();
        }
        if let Some(i) = pick {
            let tx = self.inbox_tx.clone();
            sys::pick_files(
                false,
                crate::i18n::tr("Choose an app, file or folder"),
                move |files| {
                    if let Some(f) = files.into_iter().next() {
                        let _ = tx.send(Inbox::LauncherSlot(i, f));
                        ctx.request_repaint();
                    }
                },
            );
        }
    }
}

/// "Visual Studio Code" from "C:\…\Visual Studio Code.lnk".
fn stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned())
}
