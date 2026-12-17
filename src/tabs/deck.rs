//! Phone: the phone remote (`deck.rs`). Off, a short explanation and Turn on;
//! on, the code to scan, the phones asking to join and the ones allowed.

use eframe::egui::{self, Align2, Color32, Rect, Ui, Vec2};

use super::at;
use crate::icons::Icon;
use crate::store::DeckPhone;
use crate::theme::{self, Palette, kind};
use crate::{Brim, deck, ui};

impl Brim {
    pub(crate) fn deck_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let chip = Rect::from_min_max(at(card, 16.0, 178.0), at(card, 94.0, 202.0));
        let Some(dk) = &self.deck else {
            p.text(
                at(card, 16.0, 49.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Your phone, as a remote for this PC"),
                theme::medium(14.0),
                pal.icon_on,
            );
            let lines = [
                crate::i18n::tr("A touchpad, media keys and a slide clicker."),
                crate::i18n::tr("Nothing to install: your phone's browser opens it."),
                crate::i18n::tr("Off until you turn it on. You allow each phone here."),
            ];
            for (i, l) in lines.iter().enumerate() {
                p.text(
                    at(card, 16.0, 66.5 + 17.0 * i as f32),
                    Align2::LEFT_CENTER,
                    *l,
                    theme::sans(11.5),
                    pal.dim,
                );
            }
            if let Some(err) = &self.deck_error {
                ui::text(
                    &p,
                    at(card, 16.0, 130.0),
                    Align2::LEFT_CENTER,
                    err,
                    theme::sans(11.5),
                    kind::RED,
                    368.0,
                );
            }
            if self.on_chip(
                ui,
                chip,
                "deck-on",
                Icon::Power,
                crate::i18n::tr("Turn on"),
                pal,
            ) {
                self.deck_switch(true, &ctx);
            }
            return;
        };

        let url = dk.url.clone();
        let (pending, allowed) = {
            let ph = dk.phones.lock().unwrap();
            (ph.pending.clone(), ph.allowed.clone())
        };
        let qr_rect = Rect::from_min_size(at(card, 16.0, 36.0), Vec2::splat(132.0));
        p.rect_filled(qr_rect, 12.0, Color32::WHITE);
        let tex = self.images.set(&ctx, "deck-qr", dk.qr.clone());
        egui::Image::new((tex.id(), Vec2::splat(116.0))).paint_at(ui, qr_rect.shrink(8.0));

        let x = 164.0;
        let w = 220.0;
        p.text(
            at(card, x, 46.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("PHONE REMOTE"),
            theme::mono(10.0),
            pal.dim,
        );
        p.text(
            at(card, x, 64.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Scan with your phone's camera"),
            theme::semibold(13.5),
            pal.icon_on,
        );
        ui::text(
            &p,
            at(card, x, 82.0),
            Align2::LEFT_CENTER,
            &url,
            theme::mono(10.0),
            pal.dim,
            w,
        );

        // Phones asking first, then the allowed ones; three rows fit.
        let mut rows: Vec<(String, String, bool)> = pending
            .into_iter()
            .map(|(id, name)| (id, name, false))
            .collect();
        for phone in &self.store.settings.deck_phones {
            if allowed.contains(&phone.id) {
                rows.push((phone.id.clone(), phone.name.clone(), true));
            }
        }
        if rows.is_empty() {
            ui::text(
                &p,
                at(card, x, 112.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("No phones yet. Ones that open the page ask here."),
                theme::sans(11.5),
                pal.dim,
                w,
            );
        }
        let font = theme::semibold(11.0);
        for (i, (id, name, ok)) in rows.iter().take(3).enumerate() {
            let y = 112.0 + 26.0 * i as f32;
            let label = if *ok {
                name.clone()
            } else {
                crate::i18n::trf("{} asks to join", &[&(name)])
            };
            let tw = if *ok { w - 70.0 } else { w - 110.0 };
            ui::text(
                &p,
                at(card, x, y),
                Align2::LEFT_CENTER,
                &label,
                theme::sans(12.0),
                if *ok { pal.text } else { pal.icon_on },
                tw,
            );
            let small = |x0: f32, x1: f32| {
                Rect::from_min_max(at(card, x0, y - 10.0), at(card, x1, y + 10.0))
            };
            if *ok {
                if ui::button(
                    ui,
                    small(x + w - 64.0, x + w),
                    &format!("deck-rm-{id}"),
                    None,
                    crate::i18n::tr("Remove"),
                    pal.chip,
                    pal.tile_hover,
                    pal.chip_text,
                    font.clone(),
                    10.0,
                )
                .clicked()
                {
                    self.deck_forget(id);
                }
            } else {
                if ui::button(
                    ui,
                    small(x + w - 104.0, x + w - 52.0),
                    &format!("deck-ok-{id}"),
                    None,
                    crate::i18n::tr("Allow"),
                    pal.icon_on,
                    pal.chip_on,
                    pal.chip_on_text,
                    font.clone(),
                    10.0,
                )
                .clicked()
                {
                    self.deck_allow(id, name);
                }
                if ui::button(
                    ui,
                    small(x + w - 48.0, x + w),
                    &format!("deck-no-{id}"),
                    None,
                    crate::i18n::tr("Deny"),
                    pal.chip,
                    pal.tile_hover,
                    pal.chip_text,
                    font.clone(),
                    10.0,
                )
                .clicked()
                {
                    self.deck_forget(id);
                }
            }
        }
        if rows.len() > 3 {
            p.text(
                at(card, x, 112.0 + 26.0 * 3.0 - 4.0),
                Align2::LEFT_CENTER,
                crate::i18n::trf("and {} more", &[&(rows.len() - 3)]),
                theme::sans(11.0),
                pal.dim,
            );
        }
        if self.on_chip(
            ui,
            chip,
            "deck-off",
            Icon::Power,
            crate::i18n::tr("Turn off"),
            pal,
        ) {
            self.deck_switch(false, &ctx);
        }
        // Phones ask in the background; look again now and then.
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    /// The light pill button, like the reference's Turn on.
    fn on_chip(&self, ui: &Ui, r: Rect, id: &str, icon: Icon, label: &str, pal: &Palette) -> bool {
        ui::button(
            ui,
            r,
            id,
            Some(icon),
            label,
            pal.icon_on,
            pal.chip_on,
            pal.chip_on_text,
            theme::medium(12.5),
            r.height() / 2.0,
        )
        .clicked()
    }

    pub(crate) fn deck_switch(&mut self, on: bool, ctx: &egui::Context) {
        self.deck = None;
        self.deck_error = None;
        if on {
            let ids = self
                .store
                .settings
                .deck_phones
                .iter()
                .map(|p| p.id.clone())
                .collect();
            match deck::start(ids, ctx.clone()) {
                Ok(d) => self.deck = Some(d),
                Err(e) => self.deck_error = Some(e),
            }
        }
        self.store.settings.deck_on = self.deck.is_some();
        self.store.save();
    }

    /// The Launcher's slots as the phone's Apps view lists them.
    pub(crate) fn deck_apps(&self) -> Vec<String> {
        self.store
            .settings
            .launcher
            .iter()
            .map(|s| s.clone().unwrap_or_default())
            .collect()
    }

    fn deck_allow(&mut self, id: &str, name: &str) {
        if let Some(dk) = &self.deck {
            let mut ph = dk.phones.lock().unwrap();
            ph.pending.retain(|(p, _)| p != id);
            ph.allowed.push(id.to_string());
        }
        self.store.settings.deck_phones.push(DeckPhone {
            id: id.to_string(),
            name: name.to_string(),
        });
        self.store.save();
    }

    fn deck_forget(&mut self, id: &str) {
        if let Some(dk) = &self.deck {
            let mut ph = dk.phones.lock().unwrap();
            ph.pending.retain(|(p, _)| p != id);
            ph.allowed.retain(|p| p != id);
        }
        self.store.settings.deck_phones.retain(|p| p.id != id);
        self.store.save();
    }
}
