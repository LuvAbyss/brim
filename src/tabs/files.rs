//! Files: the shelf. Drop files on the island to park them here; drag them
//! out again, open them, or send one to a phone with a QR code.

use std::path::Path;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2};

use super::at;
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::theme::{self, Palette, fade};
use crate::{Brim, Inbox, file_name, phone, sys, ui};

const TILE: Vec2 = Vec2::new(70.0, 76.0);
const STEP: f32 = 76.0;

impl Brim {
    pub(crate) fn files_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        if self.share.is_some() || self.share_error.is_some() {
            self.share_view(ui, card, pal);
            return;
        }
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        p.text(
            at(card, 18.0, 37.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Shelf"),
            theme::semibold(13.0),
            pal.text,
        );

        let send = Rect::from_min_max(at(card, 236.0, 26.0), at(card, 352.0, 47.0));
        if ui::button(
            ui,
            send,
            "send",
            Some(Icon::Phone),
            crate::i18n::tr("Send to phone"),
            pal.chip_on,
            mix_light(pal.chip_on),
            pal.chip_on_text,
            theme::semibold(11.5),
            10.5,
        )
        .clicked()
        {
            let pick = self
                .shelf_selected
                .and_then(|i| self.store.shelf.get(i))
                .or(self.store.shelf.iter().find(|p| Path::new(p).is_file()))
                .cloned();
            match pick {
                Some(path) => match phone::share(&path) {
                    Ok(s) => {
                        self.share_downloads = 0;
                        self.share = Some(s);
                    }
                    Err(e) => self.share_error = Some(e),
                },
                None => {
                    self.share_error =
                        Some(crate::i18n::tr("Put a file on the shelf first, then send it.").into())
                }
            }
        }
        let add = ui::icon_button(
            ui,
            at(card, 371.0, 36.5),
            24.0,
            Icon::Plus,
            14.0,
            pal.text,
            None,
            pal.tile_hover,
        );
        if add.on_hover_text(crate::i18n::tr("Add files")).clicked() {
            let tx = self.inbox_tx.clone();
            let repaint = ctx.clone();
            sys::pick_files(
                true,
                crate::i18n::tr("Add files to the shelf"),
                move |files| {
                    if !files.is_empty() {
                        let _ = tx.send(Inbox::ShelfFiles(files));
                        repaint.request_repaint();
                    }
                },
            );
        }

        let zone = Rect::from_min_max(at(card, 16.0, 56.0), at(card, 382.0, 140.0));
        let dragging_in = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let stroke_col = if dragging_in { pal.accent } else { pal.faint };
        if dragging_in {
            p.rect_filled(zone, 14.0, fade(pal.accent, 0.08));
        }
        ui::dashed(&p, zone, 14.0, Stroke::new(1.2, stroke_col));

        if self.store.shelf.is_empty() {
            paper_stack(&p, at(card, 48.0, 70.0), pal);
            icons::at(&p, Icon::Download, at(card, 156.0, 81.0), 15.0, pal.text);
            p.text(
                at(card, 145.0, 102.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Drop files here"),
                theme::semibold(13.0),
                pal.text,
            );
            p.text(
                at(card, 145.0, 118.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Parked here until you need them"),
                theme::sans(11.0),
                pal.dim,
            );
            return;
        }

        // Tiles in a row that scrolls sideways with the wheel.
        let inner = zone.shrink2(Vec2::new(8.0, 4.0));
        let n = self.store.shelf.len();
        let max_scroll = (n as f32 * STEP - inner.width() + 2.0).max(0.0);
        if ui.rect_contains_pointer(zone) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            self.shelf_scroll = (self.shelf_scroll - d.y - d.x).clamp(0.0, max_scroll);
        }
        self.shelf_scroll = self.shelf_scroll.clamp(0.0, max_scroll);
        let clip = inner.intersect(ui.clip_rect());
        let pc = p.with_clip_rect(clip);
        let (mut remove, mut open, mut drag) = (None, None, None);
        for (i, path) in self.store.shelf.clone().iter().enumerate() {
            let x = inner.left() + i as f32 * STEP - self.shelf_scroll;
            let tile = Rect::from_min_size(Pos2::new(x, inner.top() + 2.0), TILE);
            if tile.right() < inner.left() || tile.left() > inner.right() {
                continue;
            }
            let r = ui::drag_hit(ui, tile.intersect(clip), ("shelf", i));
            let exists = Path::new(path).exists();
            let selected = self.shelf_selected == Some(i);
            if r.hovered() || selected {
                pc.rect_filled(tile, 10.0, pal.tile);
            }
            if selected {
                pc.rect_stroke(
                    tile,
                    10.0,
                    Stroke::new(1.2, fade(pal.accent, 0.8)),
                    egui::StrokeKind::Inside,
                );
            }
            let thumb = Rect::from_center_size(
                Pos2::new(tile.center().x, tile.top() + 25.0),
                Vec2::splat(38.0),
            );
            let tex = exists
                .then(|| {
                    self.images.get(&ctx, &format!("shelf:{path}"), || {
                        Source::Shell(path.clone(), 96)
                    })
                })
                .flatten();
            match tex {
                Some(tex) => {
                    let [w, h] = tex.resolution();
                    let k = (thumb.width() / w as f32).min(thumb.height() / h as f32);
                    let r =
                        Rect::from_center_size(thumb.center(), Vec2::new(w as f32, h as f32) * k);
                    egui::Image::new((tex.id(), r.size()))
                        .corner_radius(4.0)
                        .paint_at(ui, r.intersect(clip));
                }
                None => ui::letter_tile(&pc, thumb.shrink(3.0), &file_name(path), 6.0),
            }
            let name = file_name(path);
            let g = ui::para(
                &pc,
                &name,
                theme::medium(10.0),
                if exists { pal.text } else { pal.dim },
                TILE.x - 6.0,
                2,
            );
            pc.galley(
                Pos2::new(tile.center().x - g.size().x / 2.0, tile.top() + 48.0),
                g,
                pal.text,
            );
            if r.hovered() {
                let xr = ui::icon_button(
                    ui,
                    Pos2::new(tile.right() - 9.0, tile.top() + 9.0),
                    16.0,
                    Icon::X,
                    9.0,
                    pal.text,
                    Some(pal.chip),
                    pal.tile_hover,
                );
                if xr.clicked() {
                    remove = Some(i);
                    continue;
                }
            }
            if exists && r.drag_started() {
                drag = Some(path.clone());
            } else if r.double_clicked() && exists {
                open = Some(path.clone());
            } else if r.clicked() {
                self.shelf_selected = if selected { None } else { Some(i) };
            } else if r.secondary_clicked() && exists {
                sys::show_in_folder(path);
            }
            r.on_hover_text(format!(
                "{path}\nDouble-click to open · drag out to copy · right-click to show in folder"
            ));
        }
        if let Some(i) = remove {
            let gone = self.store.shelf.remove(i);
            self.images.forget(&format!("shelf:{gone}"));
            self.shelf_selected = None;
            self.store.save();
        }
        if let Some(path) = open {
            sys::open(&path);
            self.close();
        }
        if let Some(path) = drag {
            sys::drag_out(&[path]);
        }
    }

    fn share_view(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let mut stop = false;
        if let Some(share) = &self.share {
            let qr_rect = Rect::from_min_size(at(card, 22.0, 36.0), Vec2::splat(176.0));
            p.rect_filled(qr_rect, 14.0, Color32::WHITE);
            let tex = self.images.set(&ctx, "share-qr", share.qr.clone());
            egui::Image::new((tex.id(), Vec2::splat(156.0))).paint_at(ui, qr_rect.shrink(10.0));
            let x = card.left() + 214.0;
            let w = 168.0;
            p.text(
                Pos2::new(x, card.top() + 44.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("SEND TO PHONE"),
                theme::mono(10.0),
                pal.dim,
            );
            ui::text(
                &p,
                Pos2::new(x, card.top() + 64.0),
                Align2::LEFT_CENTER,
                &share.file_name,
                theme::semibold(14.0),
                pal.text,
                w,
            );
            let g = ui::para(
                &p,
                crate::i18n::tr("Point your phone's camera at the code to download it."),
                theme::sans(11.5),
                pal.text,
                w,
                3,
            );
            p.galley(Pos2::new(x, card.top() + 80.0), g, pal.text);
            p.text(
                Pos2::new(x, card.top() + 124.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Both need the same Wi-Fi."),
                theme::sans(11.0),
                pal.dim,
            );
            let g = ui::para(&p, &share.url, theme::mono(9.5), pal.faint, w, 2);
            p.galley(Pos2::new(x, card.top() + 136.0), g, pal.dim);
            if self.share_downloads > 0 {
                p.text(
                    Pos2::new(x, card.top() + 172.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::trf("Downloaded {}×", &[&(self.share_downloads)]),
                    theme::semibold(11.5),
                    pal.accent,
                );
            }
            let b = Rect::from_min_size(Pos2::new(x, card.top() + 188.0), Vec2::new(104.0, 26.0));
            stop = ui::button(
                ui,
                b,
                "stop-share",
                Some(Icon::X),
                crate::i18n::tr("Stop sharing"),
                pal.tile,
                pal.tile_hover,
                pal.text,
                theme::semibold(11.5),
                13.0,
            )
            .clicked();
        } else if let Some(err) = self.share_error.clone() {
            icons::at(&p, Icon::Phone, at(card, 200.0, 70.0), 20.0, pal.text);
            p.text(
                at(card, 200.0, 98.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Can't send right now"),
                theme::semibold(13.0),
                pal.text,
            );
            let g = ui::para(&p, &err, theme::sans(11.5), pal.dim, 320.0, 3);
            p.galley(
                Pos2::new(card.center().x - g.size().x / 2.0, card.top() + 112.0),
                g,
                pal.dim,
            );
            let b = Rect::from_center_size(at(card, 200.0, 180.0), Vec2::new(80.0, 26.0));
            stop = ui::button(
                ui,
                b,
                "err-ok",
                None,
                "OK",
                pal.tile,
                pal.tile_hover,
                pal.text,
                theme::semibold(11.5),
                13.0,
            )
            .clicked();
        }
        if stop {
            self.share = None;
            self.share_error = None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn mix_light(c: Color32) -> Color32 {
    theme::mix(c, Color32::WHITE, 0.4)
}

/// Three loose photos, drawn as outlines, for the empty shelf.
fn paper_stack(p: &egui::Painter, o: Pos2, pal: &Palette) {
    let stroke = Stroke::new(1.2, pal.faint);
    for (dx, dy, angle, w, h) in [
        (0.0, 8.0, -0.12f32, 44.0, 40.0),
        (30.0, 2.0, 0.05, 46.0, 44.0),
        (58.0, 12.0, 0.16, 40.0, 38.0),
    ] {
        let c = o + Vec2::new(dx + w / 2.0, dy + h / 2.0);
        let (s, k) = angle.sin_cos();
        let rot = |x: f32, y: f32| c + Vec2::new(x * k - y * s, x * s + y * k);
        let pts = vec![
            rot(-w / 2.0, -h / 2.0),
            rot(w / 2.0, -h / 2.0),
            rot(w / 2.0, h / 2.0),
            rot(-w / 2.0, h / 2.0),
        ];
        p.add(Shape::convex_polygon(pts.clone(), pal.body, stroke));
        let inner = vec![
            rot(-w / 2.0 + 5.0, -h / 2.0 + 5.0),
            rot(w / 2.0 - 5.0, -h / 2.0 + 5.0),
            rot(w / 2.0 - 5.0, h / 2.0 - 11.0),
            rot(-w / 2.0 + 5.0, h / 2.0 - 11.0),
        ];
        p.add(Shape::closed_line(inner, Stroke::new(1.0, pal.faint)));
    }
}
