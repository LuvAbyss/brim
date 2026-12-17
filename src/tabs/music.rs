//! Music: the album colours behind everything, cover art with the playing
//! app's badge, title and artist, previous / play-pause / next, the wave
//! progress bar with times, and the volume.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

use super::{at, empty_state};
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::media::{MediaCmd, fmt_time};
use crate::store::MusicBackground;
use crate::theme::{self, CARD_RADIUS, Palette, fade, mix};
use crate::{Brim, audio::AudioCmd, sys, ui};

impl Brim {
    pub(crate) fn music_backdrop(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let available = self.media.lock().unwrap().available;
        if self.store.settings.music_background != MusicBackground::Album || !available {
            return;
        }
        let Some(glow) = self.art_glow.clone() else {
            return;
        };
        ui::image_fill(ui, &glow, card, CARD_RADIUS, Color32::from_white_alpha(235));
        let p = ui.painter();
        p.rect_filled(card, CARD_RADIUS, fade(pal.body, 0.42));
        // Darker towards the bottom, where the times and volume sit.
        let mut mesh = Mesh::default();
        let mid = card.top() + card.height() * 0.42;
        let (clear, dark) = (Color32::TRANSPARENT, fade(pal.body, 0.62));
        let inset = Rect::from_min_max(
            Pos2::new(card.left() + 1.0, mid),
            Pos2::new(card.right() - 1.0, card.bottom() - CARD_RADIUS * 0.6),
        );
        mesh.colored_vertex(inset.left_top(), clear);
        mesh.colored_vertex(inset.right_top(), clear);
        mesh.colored_vertex(inset.right_bottom(), dark);
        mesh.colored_vertex(inset.left_bottom(), dark);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
        let foot = Rect::from_min_max(Pos2::new(card.left(), inset.bottom()), card.max);
        p.rect_filled(
            foot,
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: CARD_RADIUS as u8,
                se: CARD_RADIUS as u8,
            },
            dark,
        );
    }

    pub(crate) fn music_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let m = self.media.lock().unwrap().clone();
        let p = ui.painter().clone();

        // Palette button: album colours behind the card, or plain. A rounded
        // square with the paint dots in the accent.
        let raised = mix(pal.body, Color32::WHITE, 0.12);
        let pr = Rect::from_center_size(at(card, 373.5, 18.5), Vec2::splat(24.0));
        let pb = ui::hit(ui, pr, "music-palette");
        p.rect_filled(
            pr,
            7.0,
            if pb.hovered() {
                mix(pal.body, Color32::WHITE, 0.2)
            } else {
                raised
            },
        );
        icons::at(&p, Icon::Palette, pr.center(), 15.0, pal.icon_on);
        for (x, y) in [(8.0, 9.0), (12.0, 7.0), (7.5, 13.5)] {
            let d = Vec2::new(x - 12.0, y - 12.0) * (15.0 / 24.0);
            p.circle_filled(pr.center() + d, 1.3 * 15.0 / 24.0 + 0.4, pal.accent);
        }
        if pb.clicked() {
            let s = &mut self.store.settings;
            s.music_background = if s.music_background == MusicBackground::Album {
                MusicBackground::Plain
            } else {
                MusicBackground::Album
            };
            self.store.save();
        }

        if !m.available {
            empty_state(
                ui,
                card,
                70.0,
                Icon::Music,
                crate::i18n::tr("Nothing playing"),
                crate::i18n::tr("Play something in any app and it shows up here."),
                pal,
            );
            return;
        }

        // Cover art with the playing app's badge on its corner.
        let art = Rect::from_min_size(at(card, 22.0, 32.0), Vec2::splat(74.0));
        match &self.art {
            Some(tex) => ui::image_fill(ui, tex, art, 12.0, Color32::WHITE),
            None => {
                p.rect_filled(art, 12.0, raised);
            }
        }
        // The badge sits on a dark tile, cut out of the art by a body-coloured ring.
        let badge =
            Rect::from_center_size(art.right_bottom() - Vec2::splat(5.5), Vec2::splat(24.0));
        p.rect_filled(badge.expand(3.0), 9.0, pal.body);
        p.rect_filled(badge, 6.0, Color32::from_rgb(0x26, 0x26, 0x2A));
        let icon = (!m.app.is_empty()).then(|| {
            let path = sys::app_icon_path(&m.app);
            self.images
                .get(&ctx, &format!("app:{}", m.app), || Source::Shell(path, 48))
        });
        match icon.flatten() {
            Some(tex) => ui::image_fill(ui, &tex, badge.shrink(4.0), 2.0, Color32::WHITE),
            None => ui::letter_tile(&p, badge, &m.app_name(), 6.0),
        }

        // Title and artist.
        let tx = card.left() + 112.0;
        let tw = 145.0;
        // The title opens the song's words, fullscreen.
        let tr = Rect::from_min_size(at(card, 112.0, 44.0), Vec2::new(tw, 20.0));
        if ui::hit(ui, tr, "music-title")
            .on_hover_text(crate::i18n::tr("Lyrics, fullscreen"))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.lyrics_open = true;
            self.close();
        }
        ui::text(
            &p,
            Pos2::new(tx, card.top() + 53.0),
            Align2::LEFT_CENTER,
            &m.title,
            theme::bold(16.5),
            pal.icon_on,
            tw,
        );
        ui::text(
            &p,
            Pos2::new(tx, card.top() + 74.0),
            Align2::LEFT_CENTER,
            &m.artist,
            theme::medium(12.5),
            fade(pal.text, 0.8),
            tw,
        );

        // Transport.
        let white = pal.icon_on;
        let hover = fade(pal.icon_on, 0.11);
        if ui::icon_button(
            ui,
            at(card, 271.0, 69.5),
            30.0,
            Icon::Prev,
            20.0,
            fade(white, 0.35),
            None,
            hover,
        )
        .clicked()
        {
            let _ = self.media_tx.send(MediaCmd::Prev);
        }
        let play_icon = if m.playing { Icon::Pause } else { Icon::Play };
        if ui::icon_button(
            ui,
            at(card, 317.5, 70.0),
            38.0,
            play_icon,
            31.5,
            white,
            None,
            hover,
        )
        .clicked()
        {
            let _ = self.media_tx.send(MediaCmd::Toggle);
        }
        if ui::icon_button(
            ui,
            at(card, 364.0, 69.5),
            30.0,
            Icon::Next,
            20.0,
            fade(white, 0.35),
            None,
            hover,
        )
        .clicked()
        {
            let _ = self.media_tx.send(MediaCmd::Next);
        }

        // Progress: the wave ripples while playing and lies flat when paused.
        let now = m.position_now();
        let frac = if m.duration > 0.0 {
            (now / m.duration) as f32
        } else {
            0.0
        };
        let play = ctx.animate_value_with_time(
            ui.scope_id().with("wave"),
            if m.playing { 1.0 } else { 0.0 },
            0.35,
        );
        let bar = Rect::from_min_max(at(card, 20.0, 118.5), at(card, 381.0, 132.5));
        let style = ui::Bar {
            style: self.store.settings.progress,
            ink: pal.icon_on,
            title: &m.title,
            play,
            t: self.motion_time(ui),
            accent: pal.accent,
            paper: Color32::WHITE,
        };
        if let Some(f) = ui::progress(ui, bar, frac, &style)
            && m.duration > 0.0
        {
            let _ = self.media_tx.send(MediaCmd::Seek(f as f64 * m.duration));
        }
        let time_col = fade(white, 0.6);
        p.text(
            at(card, 21.0, 148.0),
            Align2::LEFT_CENTER,
            fmt_time(now),
            theme::mono(11.5),
            time_col,
        );
        let left = if m.duration > 0.0 {
            format!("-{}", fmt_time(m.duration - now))
        } else {
            "--:--".into()
        };
        p.text(
            at(card, 378.0, 148.0),
            Align2::RIGHT_CENTER,
            left,
            theme::mono(11.5),
            time_col,
        );

        // Volume.
        let a = self.audio.snapshot();
        let vi = ui::hit(
            ui,
            Rect::from_center_size(at(card, 155.0, 149.0), Vec2::splat(18.0)),
            "vol-icon",
        );
        let muted = a.muted || a.volume < 0.005;
        icons::at(
            &p,
            if muted { Icon::VolumeOff } else { Icon::Volume },
            at(card, 155.0, 149.0),
            15.0,
            time_col,
        );
        if vi.clicked() {
            self.audio.send(AudioCmd::SetMute(!a.muted));
        }
        let track = Rect::from_min_max(at(card, 170.0, 141.5), at(card, 254.0, 155.5));
        let r = ui.interact(track, ui.scope_id().with("volume"), Sense::click_and_drag());
        let y = track.center().y;
        let v = if a.muted { 0.0 } else { a.volume };
        p.line_segment(
            [Pos2::new(track.left(), y), Pos2::new(track.right(), y)],
            Stroke::new(4.0, fade(pal.icon_on, 0.18)),
        );
        let x = track.left() + track.width() * v;
        p.line_segment(
            [Pos2::new(track.left(), y), Pos2::new(x, y)],
            Stroke::new(4.0, white),
        );
        if r.hovered() || r.dragged() {
            p.circle_filled(Pos2::new(x, y), 5.0, white);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if (r.dragged() || r.clicked())
            && let Some(pos) = r.interact_pointer_pos()
        {
            let nv = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            self.audio.state.lock().unwrap().volume = nv;
            self.audio.send(AudioCmd::SetVolume(nv));
        }

        if m.playing {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }
}
