//! Call: a big microphone mute button with a live level ring, the speaker and
//! microphone in use (each with a test), and a camera mirror.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2};

use super::at;
use crate::audio::AudioCmd;
use crate::icons::{self, Icon};
use crate::theme::{self, Palette, fade, kind, mix};
use crate::{Brim, camera, sys, ui};

impl Brim {
    pub(crate) fn call_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        if self.camera.is_some() {
            self.camera_view(ui, card, pal);
            return;
        }
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let a = self.audio.snapshot();
        let level = *self.audio.mic_level.lock().unwrap();

        // The mic button.
        let c = at(card, 78.0, 78.0);
        let r = ui::hit(ui, Rect::from_center_size(c, Vec2::splat(64.0)), "mic");
        let muted = a.mic_muted || !a.has_mic;
        let fill = if muted {
            mix(pal.tile, kind::RED, 0.3)
        } else {
            pal.tile
        };
        p.circle_filled(
            c,
            32.0,
            if r.hovered() {
                mix(fill, Color32::WHITE, 0.07)
            } else {
                fill
            },
        );
        icons::at(
            &p,
            if muted { Icon::MicOff } else { Icon::Mic },
            c,
            21.0,
            if muted { kind::RED } else { pal.icon_on },
        );
        if !muted {
            let lv = (level * 2.2).clamp(0.0, 1.0);
            if lv > 0.02 {
                let n = (lv * 48.0).ceil() as usize + 1;
                let pts: Vec<Pos2> = (0..n)
                    .map(|i| {
                        let ang = -std::f32::consts::FRAC_PI_2
                            + std::f32::consts::TAU * lv * i as f32 / (n - 1) as f32;
                        c + Vec2::new(ang.cos(), ang.sin()) * 35.5
                    })
                    .collect();
                p.add(Shape::line(pts, Stroke::new(2.5, pal.accent)));
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let (title, sub) = match (a.has_mic, a.mic_muted) {
            (false, _) => (
                crate::i18n::tr("No microphone"),
                crate::i18n::tr("Plug one in to talk"),
            ),
            (true, true) => (
                crate::i18n::tr("Mic muted"),
                crate::i18n::tr("Click to unmute"),
            ),
            (true, false) => (crate::i18n::tr("Mic on"), crate::i18n::tr("Click to mute")),
        };
        p.text(
            at(card, 78.0, 125.0),
            Align2::CENTER_CENTER,
            title,
            theme::semibold(12.0),
            pal.text,
        );
        p.text(
            at(card, 78.0, 140.0),
            Align2::CENTER_CENTER,
            sub,
            theme::sans(11.0),
            pal.dim,
        );
        if r.clicked() && a.has_mic {
            self.audio.state.lock().unwrap().mic_muted = !a.mic_muted;
            self.audio.send(AudioCmd::SetMicMute(!a.mic_muted));
        }

        // Devices.
        let x = card.left() + 157.0;
        p.text(
            Pos2::new(x, card.top() + 36.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Ready for calls"),
            theme::semibold(13.0),
            pal.text,
        );
        ui::text(
            &p,
            Pos2::new(x, card.top() + 52.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Check your mic and speaker before you join."),
            theme::sans(11.0),
            pal.dim,
            226.0,
        );

        let testing_mic = self.mic_test_until.is_some_and(|t| t > Instant::now());
        let rows = [
            (
                Icon::Headphones,
                if a.out_name.is_empty() {
                    crate::i18n::tr("No speaker").to_string()
                } else {
                    a.out_name.clone()
                },
                73.0,
                false,
            ),
            (
                Icon::Mic,
                if a.in_name.is_empty() {
                    crate::i18n::tr("No microphone").to_string()
                } else {
                    a.in_name.clone()
                },
                106.0,
                true,
            ),
        ];
        for (icon, name, y, is_mic) in rows {
            let row = Rect::from_min_max(
                Pos2::new(x, card.top() + y),
                Pos2::new(card.left() + 383.0, card.top() + y + 24.0),
            );
            p.rect_filled(row, 8.0, pal.tile);
            if is_mic && testing_mic {
                let w = (row.width() - 50.0) * (level * 2.2).clamp(0.0, 1.0);
                p.rect_filled(
                    Rect::from_min_size(row.min, Vec2::new(w, row.height())),
                    8.0,
                    fade(pal.accent, 0.28),
                );
            }
            icons::at(
                &p,
                icon,
                Pos2::new(row.left() + 15.0, row.center().y),
                12.0,
                pal.text,
            );
            let name_rect = Rect::from_min_max(
                row.min + Vec2::new(26.0, 0.0),
                Pos2::new(row.right() - 50.0, row.bottom()),
            );
            let nr = ui::hit(ui, name_rect, ("device", is_mic));
            let shown = ui::text(
                &p,
                Pos2::new(name_rect.left(), row.center().y),
                Align2::LEFT_CENTER,
                &name,
                theme::medium(11.5),
                if nr.hovered() { pal.icon_on } else { pal.text },
                name_rect.width() - 18.0,
            );
            icons::at(
                &p,
                Icon::ChevronDown,
                Pos2::new(shown.right() + 8.0, row.center().y),
                10.0,
                pal.dim,
            );
            if nr
                .on_hover_text(crate::i18n::tr("Choose in Windows sound settings"))
                .clicked()
            {
                sys::open(if is_mic {
                    "ms-settings:sound-defaultinputproperties"
                } else {
                    "ms-settings:sound"
                });
                self.close();
                return;
            }
            let test = Rect::from_min_max(
                Pos2::new(row.right() - 46.0, row.top() + 2.0),
                Pos2::new(row.right() - 3.0, row.bottom() - 2.0),
            );
            let label = if is_mic && testing_mic {
                crate::i18n::tr("Stop")
            } else {
                crate::i18n::tr("Test")
            };
            if ui::button(
                ui,
                test,
                &format!("test-{is_mic}"),
                None,
                label,
                pal.chip,
                pal.tile_hover,
                pal.icon_on,
                theme::semibold(11.0),
                7.0,
            )
            .clicked()
            {
                if is_mic {
                    self.mic_test_until = if testing_mic {
                        None
                    } else {
                        Some(Instant::now() + Duration::from_secs(8))
                    };
                } else {
                    self.audio.send(AudioCmd::TestTone);
                }
            }
        }
        let cam = Rect::from_min_max(at(card, 157.0, 137.0), at(card, 273.0, 163.0));
        if ui::button(
            ui,
            cam,
            "camera",
            Some(Icon::Camera),
            crate::i18n::tr("Check camera"),
            pal.tile,
            pal.tile_hover,
            pal.icon_on,
            theme::semibold(11.5),
            13.0,
        )
        .clicked()
        {
            self.camera = Some(camera::start(ctx.clone()));
        }
    }

    fn camera_view(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let area = Rect::from_min_max(at(card, 16.0, 28.0), at(card, 384.0, card.height() - 12.0));
        p.rect_filled(area, 14.0, pal.tile);
        let (frame, error) = {
            let cam = self.camera.as_ref().unwrap();
            let s = cam.shared.lock().unwrap();
            (s.frame.clone(), s.error.clone())
        };
        if let Some(e) = error {
            let g = ui::para(&p, &e, theme::sans(11.5), pal.text, area.width() - 40.0, 4);
            p.galley(area.center() - g.size() / 2.0, g, pal.text);
        } else if let Some((n, img)) = frame {
            if n != self.camera_frame {
                self.camera_frame = n;
                let _ = self.images.set(&ctx, "camera", (*img).clone());
            }
            if let Some(tex) = self.images.peek("camera") {
                let [w, h] = tex.resolution();
                let k = (area.width() / w as f32).max(area.height() / h as f32);
                let shown = Vec2::new(w as f32, h as f32) * k;
                // Crop to fill, and flip so it behaves like a mirror.
                let (cu, cv) = (
                    (area.width() / shown.x).min(1.0),
                    (area.height() / shown.y).min(1.0),
                );
                let uv = Rect::from_min_max(
                    Pos2::new(0.5 + cu / 2.0, 0.5 - cv / 2.0),
                    Pos2::new(0.5 - cu / 2.0, 0.5 + cv / 2.0),
                );
                egui::Image::new((tex.id(), area.size()))
                    .uv(uv)
                    .corner_radius(14.0)
                    .paint_at(ui, area);
            }
        } else {
            icons::at(
                &p,
                Icon::Camera,
                area.center() - Vec2::new(0.0, 8.0),
                22.0,
                pal.dim,
            );
            p.text(
                area.center() + Vec2::new(0.0, 18.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Starting the camera…"),
                theme::sans(11.5),
                pal.dim,
            );
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let done = Rect::from_center_size(
            Pos2::new(area.center().x, area.bottom() - 22.0),
            Vec2::new(78.0, 26.0),
        );
        if ui::button(
            ui,
            done,
            "cam-done",
            None,
            crate::i18n::tr("Done"),
            fade(pal.body, 0.85),
            pal.tile_hover,
            pal.icon_on,
            theme::semibold(11.5),
            13.0,
        )
        .clicked()
        {
            self.camera = None;
        }
    }
}
