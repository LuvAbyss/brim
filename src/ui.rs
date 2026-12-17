//! The small parts the card and the settings window are built from: text that
//! fits, chips, pill buttons, switches, sliders, segmented choices, the wave
//! progress bar, dashed boxes and drifting petals. Positions are absolute, so
//! layouts can follow the measured spec exactly.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Painter, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2, text::LayoutJob, text::TextWrapping,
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
pub fn para(
    p: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_string(), font, color, max_w.max(1.0));
    job.wrap = TextWrapping {
        max_width: max_w.max(1.0),
        max_rows: rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

/// Draw one line of text anchored at `pos`, cut to `max_w`.
pub fn text(
    p: &Painter,
    pos: Pos2,
    align: Align2,
    s: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Rect {
    let g = line(p, s, font, color, max_w);
    let rect = align.anchor_size(pos, g.size());
    p.galley(rect.min, g, color);
    rect
}

pub fn text_width(p: &Painter, s: &str, font: FontId) -> f32 {
    p.layout_no_wrap(s.to_string(), font, Color32::WHITE)
        .size()
        .x
}

/// A rounded chip with a label; `on` fills it light.
pub fn chip(ui: &Ui, rect: Rect, label: &str, on: bool, pal: &Palette) -> Response {
    let r = hit(ui, rect, ("chip", label));
    let label = crate::i18n::tr(label);
    let p = ui.painter();
    let fill = if on {
        pal.chip_on
    } else if r.hovered() {
        pal.tile_hover
    } else {
        pal.chip
    };
    p.rect_filled(rect, rect.height() / 2.0, fill);
    let col = if on { pal.chip_on_text } else { pal.chip_text };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        crate::theme::medium(11.5),
        col,
    );
    r
}

/// A rounded button with an optional icon and a label.
#[allow(clippy::too_many_arguments)]
pub fn button(
    ui: &Ui,
    rect: Rect,
    id: &str,
    icon: Option<Icon>,
    label: &str,
    fill: Color32,
    hover: Color32,
    color: Color32,
    font: FontId,
    radius: f32,
) -> Response {
    let r = hit(ui, rect, ("btn", id));
    let label = crate::i18n::tr(label);
    let p = ui.painter();
    p.rect_filled(rect, radius, if r.hovered() { hover } else { fill });
    let tw = if label.is_empty() {
        0.0
    } else {
        text_width(p, label, font.clone())
    };
    let iw = if icon.is_some() { 14.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        6.0
    } else {
        0.0
    };
    let start = rect.center().x - (tw + iw + gap) / 2.0;
    if let Some(i) = icon {
        icons::at(p, i, Pos2::new(start + 7.0, rect.center().y), 14.0, color);
    }
    if !label.is_empty() {
        p.text(
            Pos2::new(start + iw + gap, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            color,
        );
    }
    r
}

/// A round icon-only button; `bg` is drawn always, the hover fill only on hover.
pub fn icon_button(
    ui: &Ui,
    center: Pos2,
    size: f32,
    icon: Icon,
    icon_size: f32,
    color: Color32,
    bg: Option<Color32>,
    hover: Color32,
) -> Response {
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
    let t = ui
        .ctx()
        .animate_bool(ui.scope_id().with(("switch-anim", id)), *on);
    let p = ui.painter();
    let track = mix(pal.chip, pal.accent, t);
    p.rect_filled(
        rect,
        rect.height() / 2.0,
        if r.hovered() && !*on {
            pal.tile_hover
        } else {
            track
        },
    );
    let d = rect.height() - 6.0;
    let x = egui::lerp(
        rect.left() + 3.0 + d / 2.0..=rect.right() - 3.0 - d / 2.0,
        t,
    );
    p.circle_filled(
        Pos2::new(x, rect.center().y),
        d / 2.0,
        mix(pal.dim, Color32::WHITE, t),
    );
    if r.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// A horizontal slider with a round knob. Returns the new value while dragged or clicked.
pub fn slider(
    ui: &Ui,
    rect: Rect,
    value: f32,
    id: &str,
    pal: &Palette,
    fill: Color32,
) -> Option<f32> {
    let r = ui.interact(
        rect,
        ui.scope_id().with(("slider", id)),
        Sense::click_and_drag(),
    );
    let p = ui.painter();
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
    p.rect_filled(track, 2.0, pal.chip);
    let v = value.clamp(0.0, 1.0);
    let x = track.left() + track.width() * v;
    p.rect_filled(
        Rect::from_min_max(track.min, Pos2::new(x, track.max.y)),
        2.0,
        fill,
    );
    let knob = if r.hovered() || r.dragged() { 7.5 } else { 6.5 };
    p.circle_filled(Pos2::new(x, track.center().y), knob, Color32::WHITE);
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if r.dragged() || r.clicked() {
        r.interact_pointer_pos()
            .map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0))
    } else {
        None
    }
}

/// A row of choices in a rounded container; returns the clicked index.
pub fn segmented(
    ui: &Ui,
    rect: Rect,
    options: &[&str],
    selected: Option<usize>,
    id: &str,
    pal: &Palette,
) -> Option<usize> {
    let p = ui.painter();
    p.rect_filled(rect, rect.height() / 2.0, pal.chip);
    p.rect_stroke(
        rect,
        rect.height() / 2.0,
        Stroke::new(1.0, pal.divider),
        StrokeKind::Inside,
    );
    let w = (rect.width() - 6.0) / options.len() as f32;
    let mut clicked = None;
    for (i, o) in options.iter().enumerate() {
        let cell = Rect::from_min_size(
            Pos2::new(rect.left() + 3.0 + w * i as f32, rect.top() + 3.0),
            Vec2::new(w, rect.height() - 6.0),
        );
        let r = hit(ui, cell, (id, i));
        let on = selected == Some(i);
        if on {
            p.rect_filled(cell, cell.height() / 2.0, pal.chip_on);
        } else if r.hovered() {
            p.rect_filled(cell, cell.height() / 2.0, pal.tile_hover);
        }
        let col = if on { pal.chip_on_text } else { pal.chip_text };
        p.text(
            cell.center(),
            Align2::CENTER_CENTER,
            crate::i18n::tr(o),
            crate::theme::semibold(12.0),
            col,
        );
        if r.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// How the music progress bar is drawn this frame.
pub struct Bar<'a> {
    pub style: crate::store::Progress,
    /// The colour unplayed parts are faint shades of: white on dark surfaces.
    pub ink: Color32,
    /// The song's title: Song shape draws a shape seeded from it.
    pub title: &'a str,
    /// 1 while playing, 0 while paused, eased in between.
    pub play: f32,
    /// Seconds, for the motion. Frozen when motion is reduced.
    pub t: f64,
    pub accent: Color32,
    /// The knob and head colour.
    pub paper: Color32,
}

/// The music progress bar in any of its styles. Returns a seek fraction when
/// clicked or dragged.
pub fn progress(ui: &Ui, rect: Rect, frac: f32, bar: &Bar) -> Option<f32> {
    use crate::store::Progress;
    let resp = ui.interact(
        rect,
        ui.scope_id().with("progress"),
        Sense::click_and_drag(),
    );
    let lift = ui.ctx().animate_bool_with_time(
        resp.id.with("lift"),
        resp.hovered() || resp.dragged(),
        0.12,
    );
    let p = ui.painter();
    let frac = frac.clamp(0.0, 1.0);
    let (x0, w, cy) = (rect.left(), rect.width(), rect.center().y);
    let head = x0 + w * frac;
    let t = bar.t as f32;
    let (lit, dim) = (bar.accent, fade(bar.ink, 0.2));
    // Played parts take the accent, the rest a faint shade of the ink.
    let shade = |x: f32| if x <= head { lit } else { dim };
    match bar.style {
        Progress::Simple => {
            let h = 3.0 + 2.0 * lift;
            let track = Rect::from_center_size(rect.center(), Vec2::new(w, h));
            p.rect_filled(track, h / 2.0, dim);
            let done = Rect::from_min_max(track.min, Pos2::new(head, track.max.y));
            p.rect_filled(done, h / 2.0, lit);
            if lift > 0.01 {
                p.circle_filled(Pos2::new(head, cy), 5.5 * lift, bar.paper);
            }
        }
        Progress::Wave => {
            // A ripple behind the head, calm when paused; a straight line ahead.
            let amp = 2.85 * bar.play + 0.6 * lift;
            let steps = ((head - x0) / 2.0).ceil().max(1.0) as usize;
            let wave: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let x = x0 + (head - x0) * i as f32 / steps as f32;
                    Pos2::new(x, cy + amp * ((x - x0) * 0.32 - t * 5.0).sin())
                })
                .collect();
            p.line_segment(
                [Pos2::new(head, cy), Pos2::new(x0 + w, cy)],
                Stroke::new(2.0, dim),
            );
            p.add(egui::Shape::line(wave, Stroke::new(3.0, lit)));
            // The head is an upright tick in the ink.
            let half = 4.5 + 1.5 * lift;
            p.line_segment(
                [Pos2::new(head, cy - half), Pos2::new(head, cy + half)],
                Stroke::new(3.0, bar.ink),
            );
            p.circle_filled(Pos2::new(head, cy - half), 1.5, bar.ink);
            p.circle_filled(Pos2::new(head, cy + half), 1.5, bar.ink);
        }
        Progress::Pixels => {
            let cell = 4.0 + lift;
            let step = cell + 2.0;
            let n = (w / step).floor().max(1.0) as usize;
            let at = ((head - x0) / step) as usize;
            for i in 0..n {
                let x = x0 + i as f32 * step;
                let mut s = cell;
                if i == at {
                    s += 1.5 * bar.play * (t * 6.0).sin().abs();
                }
                let c = if i == at {
                    bar.paper
                } else {
                    shade(x + cell / 2.0)
                };
                p.rect_filled(
                    Rect::from_center_size(Pos2::new(x + cell / 2.0, cy), Vec2::splat(s)),
                    1.0,
                    c,
                );
            }
        }
        Progress::Comet => {
            p.line_segment(
                [Pos2::new(x0, cy), Pos2::new(x0 + w, cy)],
                Stroke::new(1.5, dim),
            );
            // A tail that thins and fades behind the head.
            let tail = (60.0 + 30.0 * bar.play).min(head - x0);
            let parts = 24;
            for i in 0..parts {
                let a = i as f32 / parts as f32;
                let b = (i + 1) as f32 / parts as f32;
                let (xa, xb) = (head - tail * (1.0 - a), head - tail * (1.0 - b));
                p.line_segment(
                    [Pos2::new(xa, cy), Pos2::new(xb, cy)],
                    Stroke::new(1.0 + 2.5 * b, fade(lit, b * b)),
                );
            }
            let glow = 7.0 + 2.0 * bar.play * (t * 3.0).sin().abs() + 2.0 * lift;
            p.circle_filled(Pos2::new(head, cy), glow, fade(lit, 0.22));
            p.circle_filled(Pos2::new(head, cy), 3.5 + lift, bar.paper);
        }
        Progress::SongShape => {
            let bars = song_shape(bar.title);
            let step = w / bars.len() as f32;
            let bw = (step * 0.62).max(1.5);
            let tall = rect.height() + 2.0 * lift;
            for (i, v) in bars.iter().enumerate() {
                let x = x0 + (i as f32 + 0.5) * step;
                // The bars near the head breathe with the music.
                let near = (1.0 - (x - head).abs() / (step * 4.0)).max(0.0);
                let pulse = near * bar.play * 0.25 * (t * 7.0 + i as f32 * 0.8).sin().abs();
                let h = ((v + pulse).min(1.0) * tall).max(2.0);
                p.rect_filled(
                    Rect::from_center_size(Pos2::new(x, cy), Vec2::new(bw, h)),
                    bw / 2.0,
                    shade(x),
                );
            }
        }
        Progress::Hearts => {
            let size = 9.0 + 2.0 * lift;
            let step = size + 4.0;
            let n = (w / step).floor().max(1.0) as usize;
            let at = ((head - x0) / step).min(n as f32 - 1.0) as usize;
            for i in 0..n {
                let x = x0 + (i as f32 + 0.5) * step;
                let beat = if i == at {
                    1.0 + 0.25 * bar.play * (t * 5.0).sin().max(0.0)
                } else {
                    1.0
                };
                heart(
                    p,
                    Pos2::new(x, cy),
                    size * beat,
                    shade(x - step / 2.0),
                    i <= at,
                );
            }
        }
    }
    let seek = resp.clicked() || resp.dragged();
    let at = resp.interact_pointer_pos().filter(|_| seek)?;
    Some(((at.x - x0) / w).clamp(0.0, 1.0))
}

/// 64 bar heights (0..1) that look like a song's loudness: a few slow swells
/// with some grain, quiet at the very start and end. The same title always
/// gives the same shape.
pub fn song_shape(seed: &str) -> [f32; 64] {
    // FNV-1a of the title seeds a small xorshift generator.
    let mut s = seed.bytes().fold(0x811C_9DC5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    }) | 1;
    let mut rand = move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s % 10_000) as f32 / 10_000.0
    };
    let swells: Vec<(f32, f32, f32)> = (0..3)
        .map(|k| {
            (
                1.0 + k as f32 * 1.7 + rand(),
                rand() * 6.3,
                0.5 / (k + 1) as f32,
            )
        })
        .collect();
    let mut bars = [0.0f32; 64];
    for (i, b) in bars.iter_mut().enumerate() {
        let x = i as f32 / 63.0;
        let body: f32 = swells
            .iter()
            .map(|(f, ph, a)| a * (x * f * std::f32::consts::TAU + ph).sin())
            .sum();
        let edge = 0.5 + 0.5 * (x * 12.0).min((1.0 - x) * 14.0).min(1.0);
        // The swells add up to at most ±0.92; keep them to ±0.35 around 0.62.
        *b = ((0.62 + 0.38 * body) * edge * (0.8 + 0.2 * rand())).clamp(0.2, 1.0);
    }
    bars
}

/// A heart `size` points wide centred on `c`, filled or as an outline.
pub fn heart(p: &Painter, c: Pos2, size: f32, color: Color32, filled: bool) {
    let k = size / 34.0;
    let pts: Vec<Pos2> = (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            let x = 16.0 * t.sin().powi(3);
            let y =
                13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            Pos2::new(c.x + x * k, c.y - (y + 2.5) * k)
        })
        .collect();
    if filled {
        // The curve is star-shaped around its middle, so a fan fills it.
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(c, color);
        for q in &pts {
            mesh.colored_vertex(*q, color);
        }
        for i in 0..pts.len() as u32 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % pts.len() as u32);
        }
        p.add(Shape::mesh(mesh));
    } else {
        // Separate segments: a joined outline spikes at the two sharp points.
        for i in 0..pts.len() {
            p.line_segment([pts[i], pts[(i + 1) % pts.len()]], Stroke::new(1.1, color));
        }
    }
}

/// A tall rounded slider tile (brightness, volume): filled from the bottom,
/// the value at the top and an icon at the bottom.
pub fn tall_slider(
    ui: &Ui,
    rect: Rect,
    value: Option<f32>,
    icon: Icon,
    id: &str,
    pal: &Palette,
) -> Option<f32> {
    let r = ui.interact(
        rect,
        ui.scope_id().with(("tall", id)),
        Sense::click_and_drag(),
    );
    let p = ui.painter();
    let radius = 14.0;
    p.rect_filled(rect, radius, pal.tile);
    let fill_col = Color32::from_rgb(0xED, 0xEB, 0xE6);
    let v = value.unwrap_or(0.0).clamp(0.0, 1.0);
    if v > 0.0 {
        let top = rect.bottom() - rect.height() * v;
        let f = Rect::from_min_max(Pos2::new(rect.left(), top), rect.max);
        // Keep the rounded bottom; square off the top edge unless full.
        let cr = CornerRadius {
            nw: if v > 0.97 { radius as u8 } else { 4 },
            ne: if v > 0.97 { radius as u8 } else { 4 },
            sw: radius as u8,
            se: radius as u8,
        };
        p.rect_filled(f, cr, fill_col);
    }
    let label = value.map_or("—".to_string(), |v| format!("{:.0}%", v * 100.0));
    let top_on = v > 0.86;
    let bottom_on = v > 0.12;
    let dark = Color32::from_rgb(0x2A, 0x2A, 0x2A);
    p.text(
        Pos2::new(rect.center().x, rect.top() + 15.0),
        Align2::CENTER_CENTER,
        label,
        crate::theme::mono(11.0),
        if top_on { dark } else { pal.text },
    );
    icons::at(
        p,
        icon,
        Pos2::new(rect.center().x, rect.bottom() - 17.0),
        15.0,
        if bottom_on { dark } else { pal.text },
    );
    if value.is_none() {
        return None;
    }
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if r.dragged() || r.clicked() {
        r.interact_pointer_pos()
            .map(|p| ((rect.bottom() - p.y) / rect.height()).clamp(0.0, 1.0))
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
    corner(
        Pos2::new(rect.right() - r, rect.bottom() - r),
        0.0,
        &mut pts,
    );
    corner(
        Pos2::new(rect.left() + r, rect.bottom() - r),
        90.0,
        &mut pts,
    );
    corner(Pos2::new(rect.left() + r, rect.top() + r), 180.0, &mut pts);
    pts.push(pts[0]);
    p.extend(Shape::dashed_line(&pts, stroke, 6.0, 4.0));
}

/// Paint a texture into `rect`, cropped to fill, with rounded corners.
pub fn image_fill(ui: &Ui, tex: &TextureHandle, rect: Rect, radius: f32, tint: Color32) {
    let [w, h] = tex.resolution();
    let (ia, ra) = (
        w as f32 / h.max(1) as f32,
        rect.width() / rect.height().max(1.0),
    );
    let uv = if ia > ra {
        let k = ra / ia;
        Rect::from_min_max(
            Pos2::new((1.0 - k) / 2.0, 0.0),
            Pos2::new((1.0 + k) / 2.0, 1.0),
        )
    } else {
        let k = ia / ra;
        Rect::from_min_max(
            Pos2::new(0.0, (1.0 - k) / 2.0),
            Pos2::new(1.0, (1.0 + k) / 2.0),
        )
    };
    egui::Image::new((tex.id(), rect.size()))
        .uv(uv)
        .tint(tint)
        .corner_radius(radius)
        .paint_at(ui, rect);
}

/// A coloured tile with the first letter, for things with no picture.
pub fn letter_tile(p: &Painter, rect: Rect, name: &str, radius: f32) {
    let hash = name
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let col: Color32 = egui::ecolor::Hsva::new((hash % 360) as f32 / 360.0, 0.42, 0.42, 1.0).into();
    p.rect_filled(rect, radius, col);
    let letter: String = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        crate::theme::semibold(rect.height() * 0.45),
        Color32::WHITE,
    );
}

/// The soft surfaces' drifting decoration inside the rounded `rect`. `t` is
/// seconds; `alpha` fades the whole thing.
pub fn ambience(
    p: &Painter,
    kind: crate::theme::Ambience,
    rect: Rect,
    radius: f32,
    t: f64,
    alpha: f32,
) {
    use crate::theme::Ambience;
    let p = p.with_clip_rect(rect.shrink(1.0).intersect(p.clip_rect()));
    // Stay clear of the rounded corners.
    let inside = |q: Pos2, pad: f32| {
        let dx = ((q.x - rect.center().x).abs() - rect.width() / 2.0 + radius).max(0.0);
        let dy = ((q.y - rect.center().y).abs() - rect.height() / 2.0 + radius).max(0.0);
        rect.shrink(pad).contains(q) && dx.hypot(dy) < radius - pad
    };
    // A fixed pseudo-random 0..1 for item `i`, different per `salt`.
    let r = |i: usize, salt: f32| {
        ((i as f32 * 91.7 + salt * 13.3).sin() * 24_634.6)
            .fract()
            .abs()
    };
    let ts = t as f32;
    let at = |fx: f32, fy: f32| {
        Pos2::new(
            rect.left() + fx * rect.width(),
            rect.top() + fy * rect.height(),
        )
    };
    match kind {
        Ambience::None => {}
        Ambience::Petals => petals(&p, rect, radius, t, crate::theme::hex(0x7A5A66), alpha),
        Ambience::Hearts => {
            // Small hearts floating up, swaying, fading out near the top.
            for i in 0..8 {
                let speed = 0.035 + 0.03 * r(i, 1.0);
                let rise = (ts * speed + r(i, 2.0)).fract();
                let sway = 0.03 * (ts * 0.9 + i as f32 * 1.3).sin();
                let q = at(
                    (0.06 + 0.88 * r(i, 3.0) + sway).clamp(0.0, 1.0),
                    1.05 - 1.1 * rise,
                );
                if inside(q, 6.0) {
                    let a = (rise * 4.0).min(1.0) * (1.0 - rise) * 60.0 * alpha;
                    let c = Color32::from_rgba_unmultiplied(246, 168, 190, a as u8);
                    heart(&p, q, 7.0 + 5.0 * r(i, 4.0), c, true);
                }
            }
        }
        Ambience::Stars => {
            // Four-point sparkles that slowly brighten and fade where they sit.
            for i in 0..14 {
                let q = at(r(i, 5.0), r(i, 6.0));
                if !inside(q, 5.0) {
                    continue;
                }
                let glint = (0.5 + 0.5 * (ts * (0.6 + r(i, 7.0)) + i as f32 * 2.1).sin()).powi(3);
                let a = (glint * 120.0 * alpha) as u8;
                if a < 4 {
                    continue;
                }
                let c = Color32::from_rgba_unmultiplied(222, 206, 255, a);
                let (long, short) = (2.5 + 3.5 * glint + 2.0 * r(i, 8.0), 0.9);
                let star = [
                    q + Vec2::new(0.0, -long),
                    q + Vec2::new(short, -short),
                    q + Vec2::new(long, 0.0),
                    q + Vec2::new(short, short),
                    q + Vec2::new(0.0, long),
                    q + Vec2::new(-short, short),
                    q + Vec2::new(-long, 0.0),
                    q + Vec2::new(-short, -short),
                ];
                p.add(egui::Shape::convex_polygon(star.to_vec(), c, Stroke::NONE));
            }
        }
        Ambience::Orbs => {
            // A few large, soft glows wandering on slow loops.
            for i in 0..4 {
                let (fx, fy) = (0.13 + 0.07 * r(i, 9.0), 0.1 + 0.06 * r(i, 10.0));
                let q = at(
                    0.5 + 0.38 * (ts * fx + i as f32 * 1.6).sin(),
                    0.5 + 0.32 * (ts * fy + i as f32 * 2.4).cos(),
                );
                let size = 18.0 + 14.0 * r(i, 11.0);
                let warm = if i % 2 == 0 {
                    (255, 186, 150)
                } else {
                    (255, 222, 180)
                };
                // Many faint layers, so the edge fades instead of showing rings.
                for k in 0..10 {
                    let a = 4.0 * alpha;
                    let c = Color32::from_rgba_unmultiplied(warm.0, warm.1, warm.2, a as u8);
                    p.circle_filled(q, size * (1.0 - k as f32 * 0.085), c);
                }
            }
        }
    }
}

fn petals(p: &Painter, rect: Rect, radius: f32, t: f64, color: Color32, alpha: f32) {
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
        p.add(Shape::convex_polygon(
            pts,
            fade(color, alpha * (0.55 + rnd(8.0) * 0.45)),
            Stroke::NONE,
        ));
    }
}

/// A colour fading to nothing from the top of `rect` to its bottom, kept inside
/// a rounded rectangle of `radius` whose top edge is `rect`'s.
pub fn vertical_fade(rect: Rect, radius: f32, color: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    let rows = 16;
    for i in 0..=rows {
        let t = i as f32 / rows as f32;
        let y = rect.top() + t * rect.height();
        let dy = y - rect.top();
        let inset = if dy < radius {
            radius - (radius * radius - (radius - dy).powi(2)).max(0.0).sqrt()
        } else {
            0.0
        };
        let c = color.gamma_multiply((1.0 - t).powi(2));
        mesh.colored_vertex(Pos2::new(rect.left() + inset, y), c);
        mesh.colored_vertex(Pos2::new(rect.right() - inset, y), c);
        if i > 0 {
            let b = (i * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    egui::Shape::mesh(mesh)
}

/// Points of the concave shoulder left of a notch whose top-left corner is `corner`
/// (`dir` -1) or right of one whose top-right corner is `corner` (`dir` 1): an arc
/// from the screen edge, `size` out, curving down into the notch's side.
pub fn shoulder_arc(corner: Pos2, size: f32, dir: f32) -> Vec<Pos2> {
    let c = Pos2::new(corner.x + dir * size, corner.y + size);
    (0..=8)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / 8.0;
            Pos2::new(c.x - dir * size * a.sin(), c.y - size * a.cos())
        })
        .collect()
}

/// Both shoulders of a notch at `rect`, filled with `color`.
pub fn shoulders(rect: Rect, size: f32, color: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for (corner, dir) in [(rect.left_top(), -1.0), (rect.right_top(), 1.0)] {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, color);
        let arc = shoulder_arc(corner, size, dir);
        for p in &arc {
            mesh.colored_vertex(*p, color);
        }
        for i in 1..arc.len() as u32 {
            mesh.add_triangle(base, base + i, base + i + 1);
        }
    }
    egui::Shape::mesh(mesh)
}

/// A colour wheel (hue around, white in the middle) over a black-to-full
/// brightness bar, editing `rgb`. Returns true when it changed.
pub fn color_wheel(ui: &Ui, rect: Rect, rgb: &mut [u8; 3], id: &str) -> bool {
    use egui::epaint::Hsva;
    let p = ui.painter();
    let d = rect.width().min(rect.height() - 26.0);
    let c = Pos2::new(rect.center().x, rect.top() + d / 2.0);
    let rad = d / 2.0;
    let mut hsv = Hsva::from_srgb(*rgb);
    // The wheel: rings of hue segments, paler towards the middle.
    let mut mesh = egui::Mesh::default();
    let (rings, segs) = (8, 48);
    for ring in 0..=rings {
        let s = ring as f32 / rings as f32;
        for seg in 0..=segs {
            let h = seg as f32 / segs as f32;
            let a = h * std::f32::consts::TAU;
            let col: Color32 = Hsva::new(h, s, 1.0, 1.0).into();
            mesh.colored_vertex(c + Vec2::angled(a) * rad * s, col);
        }
    }
    let row = (segs + 1) as u32;
    for ring in 0..rings as u32 {
        for seg in 0..segs as u32 {
            let (a, b) = (ring * row + seg, (ring + 1) * row + seg);
            mesh.add_triangle(a, b, b + 1);
            mesh.add_triangle(a, b + 1, a + 1);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    let knob = c + Vec2::angled(hsv.h * std::f32::consts::TAU) * rad * hsv.s;
    p.circle_stroke(knob, 6.0, Stroke::new(2.0, Color32::WHITE));
    p.circle_stroke(knob, 7.5, Stroke::new(1.0, Color32::from_black_alpha(120)));
    let mut changed = false;
    let wheel = hit(ui, Rect::from_center_size(c, Vec2::splat(d)), (id, "wheel"));
    if (wheel.dragged() || wheel.clicked())
        && let Some(at) = wheel.interact_pointer_pos()
    {
        let v = at - c;
        hsv.h = (v.y.atan2(v.x) / std::f32::consts::TAU).rem_euclid(1.0);
        hsv.s = (v.length() / rad).min(1.0);
        changed = true;
    }
    // Brightness bar.
    let bar = Rect::from_min_size(
        Pos2::new(rect.left(), rect.bottom() - 12.0),
        Vec2::new(rect.width(), 10.0),
    );
    let mut mesh = egui::Mesh::default();
    let full: Color32 = Hsva::new(hsv.h, hsv.s, 1.0, 1.0).into();
    for (x, col) in [(bar.left(), Color32::BLACK), (bar.right(), full)] {
        mesh.colored_vertex(Pos2::new(x, bar.top()), col);
        mesh.colored_vertex(Pos2::new(x, bar.bottom()), col);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(egui::Shape::mesh(mesh));
    p.circle_filled(
        Pos2::new(bar.left() + bar.width() * hsv.v, bar.center().y),
        6.0,
        Color32::WHITE,
    );
    let b = hit(ui, bar.expand(4.0), (id, "bar"));
    if (b.dragged() || b.clicked())
        && let Some(at) = b.interact_pointer_pos()
    {
        hsv.v = ((at.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
        changed = true;
    }
    if changed {
        *rgb = hsv.to_srgb();
    }
    changed
}

#[cfg(test)]
mod tests {
    #[test]
    fn song_shape_is_steady_and_full() {
        for title in ["Evening Static", "Bohemian Rhapsody", "", "Ánh nắng"] {
            let s = super::song_shape(title);
            assert_eq!(s, super::song_shape(title), "same title, same shape");
            let tall = s.iter().filter(|v| **v >= 0.35).count();
            assert!(tall >= 48, "{title}: only {tall} of 64 bars stand up");
            assert!(s.iter().all(|v| (0.2..=1.0).contains(v)));
        }
        assert_ne!(super::song_shape("a"), super::song_shape("b"));
    }
}
