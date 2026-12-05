//! The small parts the card and the settings window are built from: text that
//! fits, chips, pill buttons, switches, sliders, segmented choices, the wave
//! progress bar, dashed boxes and drifting petals. Positions are absolute, so
//! layouts can follow the measured spec exactly.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2, text::LayoutJob, text::TextWrapping,
};

use crate::icons::{self, Icon};
use crate::theme::{Palette, fade, mix};

pub fn hit(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    r
}

pub fn drag_hit(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag())
}

/// Lay out one line, cut with "…" to fit `max_w`.
pub fn line(p: &Painter, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping::truncate_at_width(max_w.max(1.0));
    p.layout_job(job)
}

/// Lay out wrapped text with at most `rows` lines.
pub fn para(p: &Painter, text: &str, font: FontId, color: Color32, max_w: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_string(), font, color, max_w.max(1.0));
    job.wrap = TextWrapping { max_width: max_w.max(1.0), max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Draw one line of text anchored at `pos`, cut to `max_w`.
pub fn text(p: &Painter, pos: Pos2, align: Align2, s: &str, font: FontId, color: Color32, max_w: f32) -> Rect {
    let g = line(p, s, font, color, max_w);
    let rect = align.anchor_size(pos, g.size());
    p.galley(rect.min, g, color);
    rect
}

pub fn text_width(p: &Painter, s: &str, font: FontId) -> f32 {
    p.layout_no_wrap(s.to_string(), font, Color32::WHITE).size().x
}

/// A rounded chip with a label; `on` fills it light.
pub fn chip(ui: &Ui, rect: Rect, label: &str, on: bool, pal: &Palette) -> Response {
    let r = hit(ui, rect, ("chip", label));
    let p = ui.painter();
    let fill = if on { pal.chip_on } else if r.hovered() { pal.tile_hover } else { pal.chip };
    p.rect_filled(rect, rect.height() / 2.0, fill);
    let col = if on { pal.chip_on_text } else { pal.chip_text };
    p.text(rect.center(), Align2::CENTER_CENTER, label, crate::theme::medium(11.5), col);
    r
}

/// A rounded button with an optional icon and a label.
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &Ui, rect: Rect, id: &str, icon: Option<Icon>, label: &str, fill: Color32, hover: Color32, color: Color32, font: FontId, radius: f32) -> Response {
    let r = hit(ui, rect, ("btn", id));
    let p = ui.painter();
    p.rect_filled(rect, radius, if r.hovered() { hover } else { fill });
    let tw = if label.is_empty() { 0.0 } else { text_width(p, label, font.clone()) };
    let iw = if icon.is_some() { 14.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() { 6.0 } else { 0.0 };
    let start = rect.center().x - (tw + iw + gap) / 2.0;
    if let Some(i) = icon {
        icons::at(p, i, Pos2::new(start + 7.0, rect.center().y), 14.0, color);
    }
    if !label.is_empty() {
        p.text(Pos2::new(start + iw + gap, rect.center().y), Align2::LEFT_CENTER, label, font, color);
    }
    r
}

/// A round icon-only button; `bg` is drawn always, the hover fill only on hover.
pub fn icon_button(ui: &Ui, center: Pos2, size: f32, icon: Icon, icon_size: f32, color: Color32, bg: Option<Color32>, hover: Color32) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let r = hit(ui, rect, ("icon", center.x as i32, center.y as i32));
    let p = ui.painter();
    if let Some(bg) = bg {
        p.circle_filled(center, size / 2.0, if r.hovered() { hover } else { bg });
    } else if r.hovered() {
        p.circle_filled(center, size / 2.0, hover);
    }
    icons::at(p, icon, center, icon_size, color);
    r
}

/// An on/off switch, 46×26 by default.
pub fn switch(ui: &Ui, rect: Rect, on: &mut bool, id: &str, pal: &Palette) -> bool {
    let r = hit(ui, rect, ("switch", id));
    let t = ui.ctx().animate_bool(ui.scope_id().with(("switch-anim", id)), *on);
    let p = ui.painter();
    let track = mix(pal.chip, pal.accent, t);
    p.rect_filled(rect, rect.height() / 2.0, if r.hovered() && !*on { pal.tile_hover } else { track });
    let d = rect.height() - 6.0;
    let x = egui::lerp(rect.left() + 3.0 + d / 2.0..=rect.right() - 3.0 - d / 2.0, t);
    p.circle_filled(Pos2::new(x, rect.center().y), d / 2.0, mix(pal.dim, Color32::WHITE, t));
    if r.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// A horizontal slider with a round knob. Returns the new value while dragged or clicked.
pub fn slider(ui: &Ui, rect: Rect, value: f32, id: &str, pal: &Palette, fill: Color32) -> Option<f32> {
    let r = ui.interact(rect, ui.scope_id().with(("slider", id)), Sense::click_and_drag());
    let p = ui.painter();
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
    p.rect_filled(track, 2.0, pal.chip);
    let v = value.clamp(0.0, 1.0);
    let x = track.left() + track.width() * v;
    p.rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.max.y)), 2.0, fill);
    let knob = if r.hovered() || r.dragged() { 7.5 } else { 6.5 };
    p.circle_filled(Pos2::new(x, track.center().y), knob, Color32::WHITE);
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if r.dragged() || r.clicked() {
        r.interact_pointer_pos().map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0))
    } else {
        None
    }
}

/// A row of choices in a rounded container; returns the clicked index.
pub fn segmented(ui: &Ui, rect: Rect, options: &[&str], selected: Option<usize>, id: &str, pal: &Palette) -> Option<usize> {
    let p = ui.painter();
    p.rect_filled(rect, rect.height() / 2.0, pal.chip);
    p.rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.0, pal.divider), StrokeKind::Inside);
    let w = (rect.width() - 6.0) / options.len() as f32;
    let mut clicked = None;
    for (i, o) in options.iter().enumerate() {
        let cell = Rect::from_min_size(Pos2::new(rect.left() + 3.0 + w * i as f32, rect.top() + 3.0), Vec2::new(w, rect.height() - 6.0));
        let r = hit(ui, cell, (id, i));
        let on = selected == Some(i);
        if on {
            p.rect_filled(cell, cell.height() / 2.0, pal.chip_on);
        } else if r.hovered() {
            p.rect_filled(cell, cell.height() / 2.0, pal.tile_hover);
        }
        let col = if on { pal.chip_on_text } else { pal.chip_text };
        p.text(cell.center(), Align2::CENTER_CENTER, *o, crate::theme::semibold(12.0), col);
        if r.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// The music progress bar: a wave up to the playhead while playing (flat when
/// paused), a short upright knob, then a plain track. Returns a seek fraction.
#[allow(clippy::too_many_arguments)]
pub fn progress(ui: &Ui, rect: Rect, frac: f32, wave: f32, phase: f32, wavy: bool, accent: Color32, track: Color32) -> Option<f32> {
    let r = ui.interact(rect, ui.scope_id().with("progress"), Sense::click_and_drag());
    let p = ui.painter();
    let y = rect.center().y;
    let x = rect.left() + rect.width() * frac.clamp(0.0, 1.0);
    p.line_segment([Pos2::new(x + 4.0, y), Pos2::new(rect.right(), y)], Stroke::new(2.0, track));
    if wavy {
        let amp = 2.6 * wave;
        let pts: Vec<Pos2> = (0..=((x - rect.left()) / 1.5).max(1.0) as usize)
            .map(|i| {
                let px = (rect.left() + i as f32 * 1.5).min(x - 2.0);
                Pos2::new(px, y + amp * ((px - rect.left()) / 15.0 * std::f32::consts::TAU - phase).sin())
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(2.0, accent)));
    } else {
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(x, y)], Stroke::new(2.0, accent));
    }
    let knob = Rect::from_center_size(Pos2::new(x, y), Vec2::new(3.0, if r.hovered() || r.dragged() { 14.0 } else { 12.0 }));
    p.rect_filled(knob, 1.5, Color32::WHITE);
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if r.drag_stopped() || r.clicked() {
        r.interact_pointer_pos().map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0))
    } else {
        None
    }
}

/// A tall rounded slider tile (brightness, volume): filled from the bottom,
/// the value at the top and an icon at the bottom.
pub fn tall_slider(ui: &Ui, rect: Rect, value: Option<f32>, icon: Icon, id: &str, pal: &Palette) -> Option<f32> {
    let r = ui.interact(rect, ui.scope_id().with(("tall", id)), Sense::click_and_drag());
    let p = ui.painter();
    let radius = 14.0;
    p.rect_filled(rect, radius, pal.tile);
    let fill_col = Color32::from_rgb(0xED, 0xEB, 0xE6);
    let v = value.unwrap_or(0.0).clamp(0.0, 1.0);
    if v > 0.0 {
        let top = rect.bottom() - rect.height() * v;
        let f = Rect::from_min_max(Pos2::new(rect.left(), top), rect.max);
        // Keep the rounded bottom; square off the top edge unless full.
        let cr = CornerRadius { nw: if v > 0.97 { radius as u8 } else { 4 }, ne: if v > 0.97 { radius as u8 } else { 4 }, sw: radius as u8, se: radius as u8 };
        p.rect_filled(f, cr, fill_col);
    }
    let label = value.map_or("—".to_string(), |v| format!("{:.0}%", v * 100.0));
    let top_on = v > 0.86;
    let bottom_on = v > 0.12;
    let dark = Color32::from_rgb(0x2A, 0x2A, 0x2A);
    p.text(Pos2::new(rect.center().x, rect.top() + 15.0), Align2::CENTER_CENTER, label, crate::theme::mono(11.0), if top_on { dark } else { pal.text });
    icons::at(p, icon, Pos2::new(rect.center().x, rect.bottom() - 17.0), 15.0, if bottom_on { dark } else { pal.text });
    if value.is_none() {
        return None;
    }
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if r.dragged() || r.clicked() {
        r.interact_pointer_pos().map(|p| ((rect.bottom() - p.y) / rect.height()).clamp(0.0, 1.0))
    } else {
        None
    }
}

/// A dashed rounded rectangle outline.
pub fn dashed(p: &Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut pts = Vec::new();
    let corner = |c: Pos2, a0: f32, pts: &mut Vec<Pos2>| {
        for i in 0..=6 {
            let a = (a0 + 90.0 * i as f32 / 6.0).to_radians();
            pts.push(c + Vec2::new(a.cos(), a.sin()) * r);
        }
    };
    corner(Pos2::new(rect.right() - r, rect.top() + r), 270.0, &mut pts);
    corner(Pos2::new(rect.right() - r, rect.bottom() - r), 0.0, &mut pts);
    corner(Pos2::new(rect.left() + r, rect.bottom() - r), 90.0, &mut pts);
    corner(Pos2::new(rect.left() + r, rect.top() + r), 180.0, &mut pts);
    pts.push(pts[0]);
    p.extend(Shape::dashed_line(&pts, stroke, 6.0, 4.0));
}

/// Paint a texture into `rect`, cropped to fill, with rounded corners.
pub fn image_fill(ui: &Ui, tex: &TextureHandle, rect: Rect, radius: f32, tint: Color32) {
    let [w, h] = tex.resolution();
    let (ia, ra) = (w as f32 / h.max(1) as f32, rect.width() / rect.height().max(1.0));
    let uv = if ia > ra {
        let k = ra / ia;
        Rect::from_min_max(Pos2::new((1.0 - k) / 2.0, 0.0), Pos2::new((1.0 + k) / 2.0, 1.0))
    } else {
        let k = ia / ra;
        Rect::from_min_max(Pos2::new(0.0, (1.0 - k) / 2.0), Pos2::new(1.0, (1.0 + k) / 2.0))
    };
    egui::Image::new((tex.id(), rect.size())).uv(uv).tint(tint).corner_radius(radius).paint_at(ui, rect);
}

/// A coloured tile with the first letter, for things with no picture.
pub fn letter_tile(p: &Painter, rect: Rect, name: &str, radius: f32) {
    let hash = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let col: Color32 = egui::ecolor::Hsva::new((hash % 360) as f32 / 360.0, 0.42, 0.42, 1.0).into();
    p.rect_filled(rect, radius, col);
    let letter: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
    p.text(rect.center(), Align2::CENTER_CENTER, letter, crate::theme::semibold(rect.height() * 0.45), Color32::WHITE);
}

/// Petals drifting across the card (Sakura surface). `t` is seconds.
pub fn petals(p: &Painter, rect: Rect, radius: f32, t: f64, color: Color32, alpha: f32) {
    const N: usize = 11;
    for i in 0..N {
        let seed = i as f32 * 12.9898;
        let rnd = |k: f32| ((seed + k).sin() * 43758.547).fract().abs();
        let speed = 6.0 + rnd(1.0) * 8.0;
        let travel = rect.width() + rect.height() + 40.0;
        let s = ((t as f32 * speed + rnd(2.0) * travel) % travel) - 20.0;
        // Drift down and to the right, with a gentle sway.
        let x = rect.left() + rnd(3.0) * rect.width() * 1.1 - rect.height() * 0.6 + s * 0.85;
        let y = rect.top() - 10.0 + s * 0.55 + (t as f32 * 0.9 + rnd(4.0) * 6.0).sin() * 6.0;
        let size = 3.0 + rnd(5.0) * 2.5;
        // Only petals wholly inside the rounded shape.
        let qx = (x - rect.center().x).abs() - rect.width() / 2.0 + radius;
        let qy = (y - rect.center().y).abs() - rect.height() / 2.0 + radius;
        let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
        if d > -size - 1.0 {
            continue;
        }
        let angle = t as f32 * (0.4 + rnd(6.0)) + rnd(7.0) * 6.0;
        let (sa, ca) = angle.sin_cos();
        let pts: Vec<Pos2> = (0..12)
            .map(|k| {
                let a = k as f32 / 12.0 * std::f32::consts::TAU;
                let (ex, ey) = (a.cos() * size, a.sin() * size * 0.55);
                Pos2::new(x + ex * ca - ey * sa, y + ex * sa + ey * ca)
            })
            .collect();
        p.add(Shape::convex_polygon(pts, fade(color, alpha * (0.55 + rnd(8.0) * 0.45)), Stroke::NONE));
    }
}
