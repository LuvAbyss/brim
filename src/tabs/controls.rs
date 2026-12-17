//! Controls: brightness and volume as tall sliders, six quick tiles
//! (Wi-Fi, Bluetooth, microphone, lock, mute, battery) and the power mode.

use eframe::egui::{Align2, Color32, Pos2, Rect, Response, Ui, Vec2};

use super::at;
use crate::audio::AudioCmd;
use crate::hw::{self, HwCmd, PowerMode};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette, kind, mix};
use crate::{Brim, ui};

impl Brim {
    pub(crate) fn controls_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let h = self.hw.snapshot();
        let a = self.audio.snapshot();

        let bright = Rect::from_min_max(at(card, 15.0, 27.0), at(card, 71.0, 147.0));
        if let Some(v) = ui::tall_slider(
            ui,
            bright,
            h.brightness.map(|b| b / 100.0),
            Icon::Sun,
            "brightness",
            pal,
        ) {
            self.hw.state.lock().unwrap().brightness = Some(v * 100.0);
            self.hw.send(HwCmd::Brightness(v * 100.0));
        }
        let vol = Rect::from_min_max(at(card, 79.0, 27.0), at(card, 135.0, 147.0));
        let shown = if a.muted { 0.0 } else { a.volume };
        let icon = if a.muted || a.volume < 0.005 {
            Icon::VolumeOff
        } else {
            Icon::Volume
        };
        if let Some(v) = ui::tall_slider(ui, vol, Some(shown), icon, "volume", pal) {
            self.audio.state.lock().unwrap().volume = v;
            self.audio.send(AudioCmd::SetVolume(v));
        }

        let col = |c: usize| card.left() + [143.0, 226.0, 308.0][c];
        let row = |r: usize| card.top() + [27.0, 91.0][r];
        let cell = |c: usize, r: usize| {
            Rect::from_min_size(Pos2::new(col(c), row(r)), Vec2::new(75.0, 56.0))
        };
        let on_off = |v: Option<bool>| match v {
            Some(true) => crate::i18n::tr("On"),
            Some(false) => crate::i18n::tr("Off"),
            None => crate::i18n::tr("Not found"),
        };

        if tile(
            ui,
            cell(0, 0),
            Icon::Wifi,
            "Wi-Fi",
            on_off(h.wifi),
            h.wifi == Some(true),
            kind::BLUE,
            pal,
        )
        .clicked()
            && let Some(on) = h.wifi
        {
            self.hw.state.lock().unwrap().wifi = Some(!on);
            self.hw.send(HwCmd::Wifi(!on));
        }
        if tile(
            ui,
            cell(1, 0),
            Icon::Bluetooth,
            "Bluetooth",
            on_off(h.bluetooth),
            h.bluetooth == Some(true),
            kind::BLUE,
            pal,
        )
        .clicked()
            && let Some(on) = h.bluetooth
        {
            self.hw.state.lock().unwrap().bluetooth = Some(!on);
            self.hw.send(HwCmd::Bluetooth(!on));
        }
        if tile(
            ui,
            cell(2, 0),
            Icon::Moon,
            crate::i18n::tr("Night light"),
            on_off(h.night_light),
            h.night_light == Some(true),
            kind::BLUE,
            pal,
        )
        .clicked()
        {
            let on = !h.night_light.unwrap_or(false);
            self.hw.state.lock().unwrap().night_light = Some(on);
            self.hw.send(HwCmd::NightLight(on));
        }
        let focus_on = h.focus == Some(true);
        if tile(
            ui,
            cell(0, 1),
            Icon::BellOff,
            crate::i18n::tr("Focus"),
            if focus_on {
                crate::i18n::tr("On")
            } else {
                crate::i18n::tr("Off")
            },
            focus_on,
            kind::BLUE,
            pal,
        )
        .clicked()
        {
            self.hw.state.lock().unwrap().focus = Some(!focus_on);
            self.hw.send(HwCmd::Focus(!focus_on));
        }
        let mute_sub = if a.muted {
            crate::i18n::tr("Muted")
        } else {
            crate::i18n::tr("Sound on")
        };
        if tile(
            ui,
            cell(1, 1),
            if a.muted {
                Icon::VolumeOff
            } else {
                Icon::Volume
            },
            crate::i18n::tr("Mute"),
            mute_sub,
            a.muted,
            kind::RED,
            pal,
        )
        .clicked()
        {
            self.audio.state.lock().unwrap().muted = !a.muted;
            self.audio.send(AudioCmd::SetMute(!a.muted));
        }
        let b = hw::battery();
        let (title, sub) = if b.present {
            (
                format!("{}%", b.percent),
                if b.charging {
                    crate::i18n::tr("Plugged in")
                } else {
                    crate::i18n::tr("On battery")
                },
            )
        } else {
            (
                crate::i18n::tr("Power").to_string(),
                crate::i18n::tr("Plugged in"),
            )
        };
        let r = tile(
            ui,
            cell(2, 1),
            Icon::Battery,
            &title,
            sub,
            b.charging,
            kind::GREEN,
            pal,
        );
        if b.present {
            // A level bar inside the battery glyph.
            let c = Pos2::new(cell(2, 1).left() + 18.0, cell(2, 1).top() + 16.0);
            let w = 6.5 * b.percent as f32 / 100.0;
            let col = if b.charging { Color32::WHITE } else { pal.text };
            ui.painter().rect_filled(
                Rect::from_min_size(c + Vec2::new(-3.6, -1.5), Vec2::new(w.max(0.8), 3.0)),
                0.5,
                col,
            );
        }
        if r.clicked() {
            crate::sys::open("ms-settings:batterysaver");
        }

        let modes = PowerMode::ALL.map(|m| m.label());
        let sel = h
            .power_mode
            .and_then(|m| PowerMode::ALL.iter().position(|x| *x == m));
        let seg = Rect::from_min_max(at(card, 15.0, 156.0), at(card, 383.0, 186.0));
        if let Some(i) = ui::segmented(ui, seg, &modes, sel, "power", pal)
            && h.power_mode.is_some()
        {
            self.hw.state.lock().unwrap().power_mode = Some(PowerMode::ALL[i]);
            self.hw.send(HwCmd::PowerMode(PowerMode::ALL[i]));
        }
    }
}

/// A quick-settings tile: an icon in a circle, a title and a status line.
/// Active tiles take on `tint`.
#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &Ui,
    rect: Rect,
    icon: Icon,
    title: &str,
    sub: &str,
    active: bool,
    tint: Color32,
    pal: &Palette,
) -> Response {
    let r = ui::hit(ui, rect, ("ctl", title));
    let p = ui.painter();
    let fill = if active {
        mix(pal.tile, tint, 0.3)
    } else {
        pal.tile
    };
    p.rect_filled(
        rect,
        12.0,
        if r.hovered() {
            mix(fill, Color32::WHITE, 0.06)
        } else {
            fill
        },
    );
    let c = Pos2::new(rect.left() + 18.0, rect.top() + 16.0);
    p.circle_filled(c, 10.5, if active { tint } else { pal.chip });
    icons::at(
        p,
        icon,
        c,
        12.0,
        if active { Color32::WHITE } else { pal.text },
    );
    ui::text(
        p,
        Pos2::new(rect.left() + 10.0, rect.top() + 36.0),
        Align2::LEFT_CENTER,
        title,
        theme::semibold(12.0),
        pal.icon_on,
        rect.width() - 14.0,
    );
    ui::text(
        p,
        Pos2::new(rect.left() + 10.0, rect.top() + 48.0),
        Align2::LEFT_CENTER,
        sub,
        theme::sans(10.5),
        pal.dim,
        rect.width() - 14.0,
    );
    r
}
