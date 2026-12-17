//! The card's tabs. Each draws itself at absolute positions inside the
//! 400-pixel card, following the layout measured in `rea-notes.md`.

mod call;
mod clips;
mod controls;
mod deck;
mod files;
mod launcher;
mod music;
mod notes;
pub(crate) mod tiles;
pub(crate) mod web;
pub(crate) mod widgets;

use eframe::egui::{Align2, Pos2, Rect, Ui};

use crate::icons::{self, Icon};
use crate::theme::{self, Palette};

/// Offset from the card's top-left corner.
pub fn at(card: Rect, x: f32, y: f32) -> Pos2 {
    card.min + eframe::egui::vec2(x, y)
}

/// An icon with a title and a line under it, centred around `y`.
pub fn empty_state(
    ui: &Ui,
    card: Rect,
    y: f32,
    icon: Icon,
    title: &str,
    body: &str,
    pal: &Palette,
) {
    let p = ui.painter();
    let cx = card.center().x;
    icons::at(p, icon, Pos2::new(cx, card.top() + y), 18.0, pal.text);
    p.text(
        Pos2::new(cx, card.top() + y + 26.0),
        Align2::CENTER_CENTER,
        title,
        theme::semibold(13.0),
        pal.text,
    );
    p.text(
        Pos2::new(cx, card.top() + y + 43.0),
        Align2::CENTER_CENTER,
        body,
        theme::sans(11.5),
        pal.dim,
    );
}

/// "now", "8m", "3h", "2d".
pub fn age(at: u64) -> String {
    let s = crate::store::now_secs().saturating_sub(at);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}
