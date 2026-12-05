//! Clipboard: what was copied, newest first, as cards coloured by kind (file,
//! link, text, image) or as a compact list. Click one to copy it again; pin
//! the ones to keep.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};

use super::{age, at};
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::store::{self, Clip, ClipKind, ClipLayout};
use crate::theme::{self, Palette, fade, kind, mix};
use crate::{Brim, ClipFilter, file_name, sys, ui};

const CARD: Vec2 = Vec2::new(111.0, 128.0);
const STEP: f32 = 122.0;

fn kind_style(k: ClipKind) -> (Icon, &'static str, Color32, Color32) {
    match k {
        ClipKind::Text => (Icon::Text, "Text", kind::TEXT_BG, kind::TEXT_FG),
        ClipKind::Link => (Icon::Globe, "Link", kind::LINK_BG, kind::LINK_FG),
        ClipKind::Files => (Icon::File, "File", kind::FILE_BG, kind::FILE_FG),
        ClipKind::Image => (Icon::Image, "Image", kind::IMAGE_BG, kind::IMAGE_FG),
    }
}

fn passes(filter: ClipFilter, c: &Clip) -> bool {
    match filter {
        ClipFilter::All => true,
        ClipFilter::Text => c.kind() == ClipKind::Text,
        ClipFilter::Links => c.kind() == ClipKind::Link,
        ClipFilter::Files => c.kind() == ClipKind::Files,
        ClipFilter::Images => c.kind() == ClipKind::Image,
    }
}

/// "example.com" and "/path?query" from a link.
fn split_link(url: &str) -> (String, String) {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    let (host, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    (host.trim_start_matches("www.").to_string(), path.to_string())
}

impl Brim {
    pub(crate) fn clips_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let p = ui.painter().clone();

        // Filter chips.
        let mut x = card.left() + 15.0;
        for (f, label) in [(ClipFilter::All, "All"), (ClipFilter::Text, "Text"), (ClipFilter::Links, "Links"), (ClipFilter::Files, "Files"), (ClipFilter::Images, "Images")] {
            let w = ui::text_width(&p, label, theme::medium(11.5)) + 18.0;
            let r = Rect::from_min_size(Pos2::new(x, card.top() + 26.0), Vec2::new(w, 20.0));
            if ui::chip(ui, r, label, self.clip_filter == f, pal).clicked() {
                self.clip_filter = f;
                self.clip_scroll = 0.0;
            }
            x += w + 4.0;
        }
        let clear = Rect::from_center_size(at(card, 333.0, 36.0), Vec2::new(40.0, 20.0));
        let r = ui::hit(ui, clear, "clear-clips");
        p.text(clear.center(), Align2::CENTER_CENTER, "Clear", theme::medium(11.5), if r.hovered() { pal.text } else { pal.chip_text });
        if r.clicked() {
            self.store.clear_clips();
            self.store.save();
            self.clip_scroll = 0.0;
        }
        let cards = self.store.settings.clip_layout == ClipLayout::Cards;
        let lr = ui::icon_button(ui, at(card, 371.0, 36.0), 22.0, if cards { Icon::Grid } else { Icon::List }, 13.0, pal.chip_text, None, pal.tile_hover);
        if lr.on_hover_text(if cards { "Show as a list" } else { "Show as cards" }).clicked() {
            self.store.settings.clip_layout = if cards { ClipLayout::List } else { ClipLayout::Cards };
            self.clip_scroll = 0.0;
            self.store.save();
        }

        let shown: Vec<usize> = (0..self.store.clips.len()).filter(|&i| passes(self.clip_filter, &self.store.clips[i])).collect();
        if shown.is_empty() {
            let (title, body) = if self.store.clips.is_empty() {
                ("Nothing copied yet", "Copy text, links, files or pictures and they line up here.")
            } else {
                ("Nothing of this kind", "Pick another filter to see the rest.")
            };
            super::empty_state(ui, card, 98.0, Icon::Clipboard, title, body, pal);
            return;
        }
        let area = Rect::from_min_max(at(card, 15.0, 54.0), at(card, 385.0, 184.0));
        let (copy, remove, pin) = if cards { self.clip_cards(ui, area, &shown, pal) } else { self.clip_list(ui, area, &shown, pal) };
        if let Some(i) = pin {
            self.store.clips[i].pinned = !self.store.clips[i].pinned;
            self.store.save();
        } else if let Some(i) = remove {
            if let Some(f) = self.store.clips[i].image.clone() {
                self.images.forget(&format!("clip:{f}"));
            }
            self.store.remove_clip(i);
            self.store.save();
        } else if let Some(i) = copy {
            self.copy_clip(i);
        }
    }

    /// Cards in a row that scrolls sideways. Returns (copy, remove, pin) indices.
    fn clip_cards(&mut self, ui: &mut Ui, area: Rect, shown: &[usize], pal: &Palette) -> (Option<usize>, Option<usize>, Option<usize>) {
        let ctx = ui.ctx().clone();
        let max_scroll = (shown.len() as f32 * STEP - 11.0 - area.width()).max(0.0);
        if ui.rect_contains_pointer(area) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            self.clip_scroll -= d.y + d.x;
        }
        self.clip_scroll = self.clip_scroll.clamp(0.0, max_scroll);
        let scroll = ctx.animate_value_with_time(ui.scope_id().with("clip-scroll"), self.clip_scroll, 0.18);
        let clip = area.expand2(Vec2::new(2.0, 2.0)).intersect(ui.clip_rect());
        let p = ui.painter().with_clip_rect(clip);
        let (mut copy, mut remove, mut pin) = (None, None, None);
        for (n, &i) in shown.iter().enumerate() {
            let x = area.left() + n as f32 * STEP - scroll;
            let r = Rect::from_min_size(Pos2::new(x, area.top()), CARD);
            if r.right() < area.left() - 4.0 || r.left() > area.right() + 4.0 {
                continue;
            }
            let c = self.store.clips[i].clone();
            let resp = ui::hit(ui, r.intersect(clip), ("clip", i));
            let hovered = resp.hovered() || ui.rect_contains_pointer(r.intersect(clip));
            let (icon, label, bg, fg) = kind_style(c.kind());
            p.rect_filled(r, 10.0, if hovered { pal.tile_hover } else { pal.tile });
            let head = Rect::from_min_size(r.min, Vec2::new(r.width(), 20.0));
            p.rect_filled(head, CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, bg);
            icons::at(&p, icon, Pos2::new(head.left() + 13.0, head.center().y), 11.0, fg);
            p.text(Pos2::new(head.left() + 22.0, head.center().y), Align2::LEFT_CENTER, label, theme::semibold(11.0), fg);
            let newest = i == 0;
            if newest {
                p.circle_filled(Pos2::new(head.right() - 32.0, head.center().y), 2.2, pal.accent);
                p.text(Pos2::new(head.right() - 8.0, head.center().y), Align2::RIGHT_CENTER, "Now", theme::semibold(10.5), pal.icon_on);
            } else {
                p.text(Pos2::new(head.right() - 8.0, head.center().y), Align2::RIGHT_CENTER, age(c.at), theme::mono(10.0), fade(pal.icon_on, 0.75));
            }

            let body_x = r.left() + 10.0;
            let w = r.width() - 20.0;
            let foot_y = r.bottom() - 13.0;
            let foot = match c.kind() {
                ClipKind::Text => {
                    let text = c.text.clone().unwrap_or_default();
                    let g = ui::para(&p, text.trim(), theme::semibold(11.0), pal.text, w, 5);
                    p.galley(Pos2::new(body_x, r.top() + 29.0), g, pal.text);
                    format!("{} chars", text.chars().count())
                }
                ClipKind::Link => {
                    let (host, path) = split_link(c.text.as_deref().unwrap_or_default());
                    ui::text(&p, Pos2::new(body_x, r.top() + 36.0), Align2::LEFT_CENTER, &host, theme::semibold(12.5), pal.text, w);
                    ui::text(&p, Pos2::new(body_x, r.top() + 53.0), Align2::LEFT_CENTER, &path, theme::sans(11.0), pal.dim, w);
                    String::new()
                }
                ClipKind::Files => {
                    let tile = Rect::from_min_size(Pos2::new(body_x, r.top() + 30.0), Vec2::splat(28.0));
                    p.rect_filled(tile, 7.0, kind::BLUE);
                    icons::at(&p, Icon::File, tile.center(), 15.0, Color32::WHITE);
                    let first = c.files.first().cloned().unwrap_or_default();
                    let mut name = file_name(&first);
                    if c.files.len() > 1 {
                        name = format!("{name} and {} more", c.files.len() - 1);
                    }
                    let g = ui::para(&p, &name, theme::semibold(11.0), pal.text, w, 2);
                    p.galley(Pos2::new(body_x, r.top() + 66.0), g, pal.text);
                    std::path::Path::new(&first).parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
                }
                ClipKind::Image => {
                    let f = c.image.clone().unwrap_or_default();
                    let pic = Rect::from_min_max(Pos2::new(r.left() + 6.0, r.top() + 26.0), Pos2::new(r.right() - 6.0, r.bottom() - 24.0));
                    let path = store::clips_dir().join(&f);
                    match self.images.get(&ctx, &format!("clip:{f}"), || Source::File(path, 240)) {
                        Some(tex) => ui::image_fill(ui, &tex, pic.intersect(clip), 6.0, Color32::WHITE),
                        None => {
                            p.rect_filled(pic, 6.0, pal.chip);
                        }
                    }
                    format!("{}×{}", c.width, c.height)
                }
            };
            let room = if hovered { 40.0 } else if c.pinned { 18.0 } else { 0.0 };
            ui::text(&p, Pos2::new(body_x, foot_y), Align2::LEFT_CENTER, &foot, theme::medium(10.5), pal.dim, w - room);
            if hovered || c.pinned {
                let pin_col = if c.pinned { pal.accent } else { pal.chip_text };
                let pr = ui::icon_button(ui, Pos2::new(r.right() - (if hovered { 30.0 } else { 12.0 }), foot_y), 18.0, Icon::Pin, 11.0, pin_col, None, pal.chip);
                if pr.clicked() {
                    pin = Some(i);
                }
            }
            if hovered {
                let xr = ui::icon_button(ui, Pos2::new(r.right() - 12.0, foot_y), 18.0, Icon::X, 10.0, pal.chip_text, None, pal.chip);
                if xr.clicked() {
                    remove = Some(i);
                }
            }
            if newest {
                p.rect_stroke(r, 10.0, Stroke::new(1.5, mix(pal.tile, pal.accent, 0.55)), StrokeKind::Inside);
            }
            self.copied_flash(&p, r, i, pal);
            if resp.clicked() && pin.is_none() && remove.is_none() {
                copy = Some(i);
            }
        }
        // Arrows when there is more to either side.
        let cy = area.center().y;
        if self.clip_scroll < max_scroll - 1.0 && ui::icon_button(ui, Pos2::new(area.right() - 15.0, cy), 24.0, Icon::ChevronRight, 13.0, pal.icon_on, Some(fade(pal.chip_on, 0.22)), fade(pal.chip_on, 0.35)).clicked() {
            self.clip_scroll = (self.clip_scroll + STEP * 2.0).min(max_scroll);
        }
        if self.clip_scroll > 1.0 && ui::icon_button(ui, Pos2::new(area.left() + 15.0, cy), 24.0, Icon::ChevronLeft, 13.0, pal.icon_on, Some(fade(pal.chip_on, 0.22)), fade(pal.chip_on, 0.35)).clicked() {
            self.clip_scroll = (self.clip_scroll - STEP * 2.0).max(0.0);
        }
        (copy, remove, pin)
    }

    /// One line per clip, scrolling up and down.
    fn clip_list(&mut self, ui: &mut Ui, area: Rect, shown: &[usize], pal: &Palette) -> (Option<usize>, Option<usize>, Option<usize>) {
        let row_h = 26.0;
        let max_scroll = (shown.len() as f32 * row_h - area.height()).max(0.0);
        if ui.rect_contains_pointer(area) {
            self.clip_scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.clip_scroll = self.clip_scroll.clamp(0.0, max_scroll);
        let clip = area.intersect(ui.clip_rect());
        let p = ui.painter().with_clip_rect(clip);
        let (mut copy, mut remove, mut pin) = (None, None, None);
        for (n, &i) in shown.iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(area.left(), area.top() + n as f32 * row_h - self.clip_scroll), Vec2::new(area.width(), row_h - 3.0));
            if r.bottom() < area.top() || r.top() > area.bottom() {
                continue;
            }
            let c = self.store.clips[i].clone();
            let resp = ui::hit(ui, r.intersect(clip), ("clip-row", i));
            let hovered = resp.hovered() || ui.rect_contains_pointer(r.intersect(clip));
            p.rect_filled(r, 8.0, if hovered { pal.tile_hover } else { pal.tile });
            let (icon, _, _, fg) = kind_style(c.kind());
            icons::at(&p, icon, Pos2::new(r.left() + 14.0, r.center().y), 12.0, fg);
            let text = match c.kind() {
                ClipKind::Files => c.files.iter().map(|f| file_name(f)).collect::<Vec<_>>().join(", "),
                ClipKind::Image => format!("Picture {}×{}", c.width, c.height),
                _ => c.text.clone().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" "),
            };
            ui::text(&p, Pos2::new(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, &text, theme::medium(11.5), pal.text, r.width() - 92.0);
            if hovered {
                if ui::icon_button(ui, Pos2::new(r.right() - 32.0, r.center().y), 18.0, Icon::Pin, 11.0, if c.pinned { pal.accent } else { pal.chip_text }, None, pal.chip).clicked() {
                    pin = Some(i);
                }
                if ui::icon_button(ui, Pos2::new(r.right() - 12.0, r.center().y), 18.0, Icon::X, 10.0, pal.chip_text, None, pal.chip).clicked() {
                    remove = Some(i);
                }
            } else {
                let label = if i == 0 { "Now".to_string() } else { age(c.at) };
                p.text(Pos2::new(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, label, theme::mono(10.0), if i == 0 { pal.accent } else { pal.dim });
                if c.pinned {
                    icons::at(&p, Icon::Pin, Pos2::new(r.right() - 44.0, r.center().y), 10.0, pal.accent);
                }
            }
            self.copied_flash(&p, r, i, pal);
            if resp.clicked() && pin.is_none() && remove.is_none() {
                copy = Some(i);
            }
        }
        (copy, remove, pin)
    }

    fn copied_flash(&self, p: &egui::Painter, r: Rect, i: usize, pal: &Palette) {
        if let Some((ci, at)) = self.copied
            && ci == i
            && at.elapsed() < Duration::from_millis(900)
        {
            let a = 1.0 - at.elapsed().as_secs_f32() / 0.9;
            p.rect_filled(r, 10.0, fade(pal.body, 0.75 * a));
            p.text(r.center(), Align2::CENTER_CENTER, "Copied", theme::semibold(12.0), fade(pal.icon_on, a));
        }
    }

    /// Put a history entry back on the clipboard and move it to the front.
    fn copy_clip(&mut self, i: usize) {
        let clip = self.store.clips[i].clone();
        let Some(cb) = self.clipboard.as_mut() else { return };
        let ok = match clip.kind() {
            ClipKind::Files => cb.set().file_list(&clip.files).is_ok(),
            ClipKind::Image => clip
                .image
                .as_ref()
                .and_then(|f| image::open(store::clips_dir().join(f)).ok())
                .map(|img| {
                    let rgba = img.to_rgba8();
                    cb.set_image(arboard::ImageData { width: rgba.width() as usize, height: rgba.height() as usize, bytes: rgba.into_raw().into() }).is_ok()
                })
                .unwrap_or(false),
            _ => cb.set_text(clip.text.clone().unwrap_or_default()).is_ok(),
        };
        if ok {
            self.clip_seq = sys::clipboard_sequence(); // don't record our own copy again
            let mut c = self.store.clips.remove(i);
            c.at = store::now_secs();
            self.store.clips.insert(0, c);
            self.store.save();
            self.copied = Some((0, Instant::now()));
            self.clip_scroll = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_split_into_host_and_path() {
        assert_eq!(super::split_link("https://www.example.com/rea-test?x=1"), ("example.com".into(), "/rea-test?x=1".into()));
        assert_eq!(super::split_link("http://example.com"), ("example.com".into(), "".into()));
    }
}
