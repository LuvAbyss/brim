//! Fullscreen lyrics: the song's lines over its cover colours, the current
//! one large and bright. Click anywhere or press Esc to close.

use eframe::egui::{self, Align2, Color32, Pos2, Sense, ViewportBuilder, ViewportId};

use crate::theme::{self, fade};
use crate::{Brim, ui};

impl Brim {
    pub(crate) fn lyrics_window(&mut self, ctx: &egui::Context) {
        let builder = ViewportBuilder::default()
            .with_title("Brim lyrics")
            .with_decorations(false)
            .with_fullscreen(true)
            .with_always_on_top()
            .with_taskbar(false);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("brim-lyrics"), builder, |ui, _| {
            let full = ui.max_rect();
            let r = ui.allocate_rect(full, Sense::click());
            if r.clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested())
            {
                self.lyrics_open = false;
            }
            let p = ui.painter().clone();
            p.rect_filled(full, 0.0, Color32::from_rgb(8, 8, 10));
            if let Some(glow) = &self.art_glow {
                ui::image_fill(ui, glow, full, 0.0, Color32::from_white_alpha(110));
                p.rect_filled(full, 0.0, Color32::from_black_alpha(120));
            }
            let m = self.media.lock().unwrap().clone();
            let l = self.lyrics.lock().unwrap();
            let pos = m.position_now();
            let cx = full.center().x;
            p.text(
                Pos2::new(cx, full.top() + 48.0),
                Align2::CENTER_CENTER,
                format!("{}  ·  {}", m.title, m.artist),
                theme::semibold(16.0),
                fade(Color32::WHITE, 0.6),
            );

            if l.lines.is_empty() {
                let msg = if l.busy {
                    crate::i18n::tr("Looking for lyrics…")
                } else {
                    crate::i18n::tr("No lyrics found for this song.")
                };
                p.text(
                    full.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    theme::semibold(28.0),
                    fade(Color32::WHITE, 0.7),
                );
                return;
            }
            let cur = l.current(pos);
            // Ease the column so the current line glides to the middle.
            let target = cur.unwrap_or(0) as f32;
            let at =
                ui.ctx()
                    .animate_value_with_time(ui.scope_id().with("lyrics-scroll"), target, 0.35);
            let step = 68.0;
            for (i, (_, text)) in l.lines.iter().enumerate() {
                let y = full.center().y + (i as f32 - at) * step;
                if y < full.top() + 90.0 || y > full.bottom() - 40.0 {
                    continue;
                }
                let d = (i as f32 - at).abs();
                let now = Some(i) == cur;
                let size = if now { 40.0 } else { 30.0 };
                let alpha = if !l.synced() {
                    0.85
                } else if now {
                    1.0
                } else {
                    (0.5 - d * 0.08).max(0.12)
                };
                let g = ui::para(
                    &p,
                    text,
                    theme::bold(size),
                    fade(Color32::WHITE, alpha),
                    (full.width() - 160.0).min(1400.0),
                    2,
                );
                let w = g.size();
                p.galley(Pos2::new(cx - w.x / 2.0, y - w.y / 2.0), g, Color32::WHITE);
            }
            ui.ctx().request_repaint();
        });
    }
}
