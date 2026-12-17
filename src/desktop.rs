//! The desktop layer: a day clock in big spaced letters and any pinned Widgets
//! tiles, sitting on the wallpaper under every window. Drag them to move them;
//! scroll on the clock to resize it.

use eframe::egui::{
    self, Color32, FontId, Pos2, Sense, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
    WindowLevel,
};
use serde::{Deserialize, Serialize};

use crate::tabs::tiles::Widget;
use crate::tabs::widgets::weekday;
use crate::theme::{self, fade};
use crate::{Brim, sys};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DayClockStyle {
    /// The weekday spaced out in big capitals, the date and time under it.
    #[default]
    Classic,
    /// The day's number large, the rest beside it.
    BigDate,
    /// Weekday, date and time on three lines.
    Stacked,
    /// The time in large even digits, the day under it.
    MonoTime,
    /// Classic's layout with the weekday drawn as hollow outlines.
    Outline,
}

impl DayClockStyle {
    pub const ALL: [DayClockStyle; 5] = [
        Self::Classic,
        Self::BigDate,
        Self::Stacked,
        Self::Outline,
        Self::MonoTime,
    ];
}

const WEEKDAYS: [&str; 7] = [
    "MONDAY",
    "TUESDAY",
    "WEDNESDAY",
    "THURSDAY",
    "FRIDAY",
    "SATURDAY",
    "SUNDAY",
];
const MONTHS: [&str; 12] = [
    "JANUARY",
    "FEBRUARY",
    "MARCH",
    "APRIL",
    "MAY",
    "JUNE",
    "JULY",
    "AUGUST",
    "SEPTEMBER",
    "OCTOBER",
    "NOVEMBER",
    "DECEMBER",
];

/// "MONDAY" as "M O N D A Y".
fn spaced(s: &str) -> String {
    s.chars().map(String::from).collect::<Vec<_>>().join(" ")
}

/// The clock's lines for now: (text, font) from top to bottom.
fn lines(style: DayClockStyle, k: f32) -> Vec<(String, FontId)> {
    let t = sys::local_time();
    let day =
        crate::i18n::tr(WEEKDAYS[weekday(t.wYear as i32, t.wMonth as u32, t.wDay as u32) as usize]);
    let month = crate::i18n::tr(MONTHS[t.wMonth as usize - 1]);
    let time = sys::clock_text(t.wHour, t.wMinute);
    match style {
        DayClockStyle::Classic | DayClockStyle::Outline => vec![
            (spaced(day), theme::bold(64.0 * k)),
            (
                format!("{} {month}, {}  ·  {time}", t.wDay, t.wYear),
                theme::semibold(20.0 * k),
            ),
        ],
        DayClockStyle::BigDate => vec![
            (t.wDay.to_string(), theme::bold(120.0 * k)),
            (format!("{day}\n{month}\n{time}"), theme::semibold(22.0 * k)),
        ],
        DayClockStyle::Stacked => vec![
            (day.to_string(), theme::bold(56.0 * k)),
            (format!("{} {month}", t.wDay), theme::bold(56.0 * k)),
            (time, theme::bold(56.0 * k)),
        ],
        DayClockStyle::MonoTime => vec![
            (time, theme::mono(110.0 * k)),
            (
                format!("{}  {} {month}", spaced(&day[..3]), t.wDay),
                theme::semibold(20.0 * k),
            ),
        ],
    }
}

impl Brim {
    pub(crate) fn desktop_layer(&mut self, ctx: &egui::Context) {
        self.live_wallpaper(ctx);
        let mut shown = Vec::new();
        if self.store.settings.day_clock {
            self.day_clock(ctx);
            shown.push("Brim day clock".to_string());
        }
        for i in 0..self.store.settings.desk_widgets.len() {
            let d = self.store.settings.desk_widgets[i];
            let title = format!("Brim widget {:?}", d.widget);
            let pal = self.pal();
            let mut remove = false;
            let moved = self.desk_window(
                ctx,
                &title,
                Pos2::new(d.at[0], d.at[1]),
                Vec2::new(180.0, 71.0),
                12.0,
                |b, ui, r| {
                    // Right-click takes it off the desktop.
                    remove |= r.secondary_clicked();
                    let t = ui.max_rect();
                    ui.painter().rect_filled(t, 0.0, pal.body);
                    ui.painter().rect_filled(t, 0.0, pal.tile);
                    b.tile(ui, d.widget, t, &pal);
                },
            );
            if remove {
                self.store.settings.desk_widgets.remove(i);
                self.store.save();
                break; // indices moved; the rest draw next frame
            }
            if let Some(at) = moved {
                self.store.settings.desk_widgets[i].at = [at.x, at.y];
                self.store.save();
            }
            shown.push(title);
        }
        // A window that's gone will need its frame stripped again if it comes back.
        self.desk_shapes.retain(|k, _| shown.contains(k));
    }

    /// Pin a Widgets tile to the desktop where the pointer is (or move it there,
    /// if it's already pinned).
    pub(crate) fn drop_on_desktop(&mut self, ctx: &egui::Context, w: Widget) {
        let Some((x, y)) = sys::cursor_pos() else {
            return;
        };
        // Desktop windows use the resting zoom, without the open card's Open size.
        let ppp = ctx.pixels_per_point() / if self.big { self.open_scale() } else { 1.0 };
        let at = [x as f32 / ppp - 90.0, y as f32 / ppp - 35.5];
        let ds = &mut self.store.settings.desk_widgets;
        match ds.iter_mut().find(|d| d.widget == w) {
            Some(d) => d.at = at,
            None => ds.push(crate::store::DeskWidget { widget: w, at }),
        }
        self.store.save();
    }

    /// The live wallpaper: its player paints its own window behind the icons.
    fn live_wallpaper(&mut self, ctx: &egui::Context) {
        let s = &self.store.settings;
        if !s.wallpaper_on || s.wallpaper_video.is_empty() {
            self.wall = None;
            return;
        }
        let look = crate::wallpaper::Look {
            hue: s.wallpaper_hue,
            saturation: s.wallpaper_saturation,
            brightness: s.wallpaper_brightness,
            contrast: s.wallpaper_contrast,
        };
        let path = s.wallpaper_video.clone();
        self.wall
            .get_or_insert_with(|| crate::wallpaper::Wall::start(ctx.clone()))
            .set(&path, look);
    }

    fn day_clock(&mut self, ctx: &egui::Context) {
        let s = self.store.settings.clone();
        let k = s.day_clock_size.clamp(0.4, 3.0);
        let color = Color32::from_rgb(
            s.day_clock_color[0],
            s.day_clock_color[1],
            s.day_clock_color[2],
        );
        // Lay the lines out first: the window is exactly as big as the words, so
        // the rest of the desktop stays clickable.
        let galleys: Vec<_> = lines(s.day_clock_style, k)
            .into_iter()
            .map(|(text, font)| {
                ctx.fonts_mut(|f| f.layout_no_wrap(text, font, Color32::PLACEHOLDER))
            })
            .collect();
        let big_date = s.day_clock_style == DayClockStyle::BigDate;
        let gap = 4.0 * k;
        let size = if big_date {
            Vec2::new(
                galleys[0].size().x + 14.0 * k + galleys[1].size().x,
                galleys[0].size().y.max(galleys[1].size().y),
            )
        } else {
            Vec2::new(
                galleys.iter().map(|g| g.size().x).fold(0.0, f32::max),
                galleys.iter().map(|g| g.size().y).sum::<f32>() + gap * (galleys.len() - 1) as f32,
            )
        } + Vec2::splat(16.0);
        let at = s
            .day_clock_at
            .map_or(Pos2::new(80.0, 120.0), |p| Pos2::new(p[0], p[1]));
        let moved = self.desk_window(ctx, "Brim day clock", at, size, 0.0, |b, ui, r| {
            // Right-click: its settings (size, style, colour).
            if r.secondary_clicked() {
                b.settings_open = true;
                b.settings_page = crate::settings_win::Page::Widgets;
            }
            if r.hovered() {
                let d = ui.input(|i| i.smooth_scroll_delta.y);
                if d != 0.0 {
                    b.store.settings.day_clock_size = (k * (1.0 + d / 600.0)).clamp(0.4, 3.0);
                    b.store.save();
                }
            }
            let full = ui.max_rect();
            let p = ui.painter();
            // A soft shadow keeps the words readable on bright wallpapers.
            let shadow = fade(Color32::BLACK, 0.35);
            let mut y = full.top() + 8.0;
            let face = if s.day_clock_style == DayClockStyle::Outline {
                bold_face(if b.geist { &b.store.settings.font } else { "" })
            } else {
                None
            };
            for (i, g) in galleys.iter().enumerate() {
                let pos = if big_date && i == 1 {
                    Pos2::new(
                        full.left() + 8.0 + galleys[0].size().x + 14.0 * k,
                        full.center().y - g.size().y / 2.0,
                    )
                } else {
                    Pos2::new(full.left() + 8.0, y)
                };
                if let (0, Some(face)) = (i, face) {
                    outline(p, face, g, pos + Vec2::splat(1.5 * k), shadow, 2.0 * k);
                    outline(p, face, g, pos, color, 1.6 * k);
                } else {
                    p.galley(pos + Vec2::splat(1.5 * k), g.clone(), shadow);
                    p.galley(pos, g.clone(), color);
                }
                if !big_date {
                    y += g.size().y + gap;
                }
            }
        });
        if let Some(at) = moved {
            self.store.settings.day_clock_at = Some([at.x, at.y]);
            self.store.save();
        }
    }

    /// A see-through window on the wallpaper, under every other window. Drag it
    /// anywhere to move it; returns where it was left after a move.
    fn desk_window(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        at: Pos2,
        size: Vec2,
        radius: f32,
        mut draw: impl FnMut(&mut Self, &mut egui::Ui, &egui::Response),
    ) -> Option<Pos2> {
        let ppp = ctx.pixels_per_point();
        // Whole pixels: a fractional size leaves the GL surface a row short.
        let size = (size * ppp).ceil() / ppp;
        let px = [(size.x * ppp) as i32, (size.y * ppp) as i32];
        if self.desk_shapes.get(title) != Some(&px)
            && let Some(h) = sys::own_window_titled(title)
        {
            // Without its frame styles Windows stops painting a dim box behind the window.
            sys::bare_popup(h);
            // shortcut: Windows leaves the top pixel row of these borderless windows white; the region cuts it off.
            sys::set_round_region(h, [0, 1, px[0], px[1], (radius * 2.0 * ppp) as i32, 0]);
            self.desk_shapes.insert(title.to_string(), px);
        }
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnBottom)
            .with_position(at)
            .with_inner_size(size);
        let mut moved = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of(title), builder, |ui, _| {
            let locked = self.store.settings.lock_desk;
            let r = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("desk-drag"),
                if locked {
                    Sense::click()
                } else {
                    Sense::click_and_drag()
                },
            );
            if r.drag_started() && !locked {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            if let Some(outer) = ui.input(|i| i.viewport().outer_rect)
                && !ui.input(|i| i.pointer.any_down())
                && (outer.min - at).length() > 1.0
            {
                moved = Some(outer.min);
            }
            draw(self, ui, &r);
        });
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        moved
    }
}

/// Brim's bold font as glyph outlines, for the Outline style: Geist Bold when
/// it's in use, else Segoe UI Bold. Read once each.
fn bold_face(family: &str) -> Option<&'static ab_glyph::FontVec> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    // One copy per family, loaded once and kept for the app's life.
    static FACES: Mutex<Option<HashMap<String, Option<&'static ab_glyph::FontVec>>>> =
        Mutex::new(None);
    let mut faces = FACES.lock().unwrap();
    *faces
        .get_or_insert_with(HashMap::new)
        .entry(family.to_string())
        .or_insert_with(|| {
            let user = crate::store::data_dir().join("fonts");
            let stem = family.replace(' ', "");
            let bytes = if stem.is_empty() {
                std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf").ok()
            } else {
                ["Bold", "ExtraBold", "SemiBold", "Regular"]
                    .iter()
                    .find_map(|w| {
                        ["ttf", "otf"]
                            .iter()
                            .find_map(|e| std::fs::read(user.join(format!("{stem}-{w}.{e}"))).ok())
                    })
            };
            ab_glyph::FontVec::try_from_vec(bytes?)
                .ok()
                .map(|f| &*Box::leak(Box::new(f)))
        })
}

/// Draw a laid-out line as hollow letters: each glyph's outline, scaled so its
/// advance matches the galley's, stroked at its place in the line.
fn outline(
    p: &egui::Painter,
    face: &ab_glyph::FontVec,
    g: &egui::Galley,
    pos: Pos2,
    color: Color32,
    width: f32,
) {
    use ab_glyph::{Font, OutlineCurve, Point};
    for row in &g.rows {
        for gl in &row.row.glyphs {
            let id = face.glyph_id(gl.chr);
            let adv = face.h_advance_unscaled(id);
            let Some(o) = face.outline(id).filter(|_| adv > 0.0) else {
                continue;
            };
            let s = gl.advance_width / adv;
            let base = pos + row.pos.to_vec2() + gl.pos.to_vec2();
            let at = |q: Point| Pos2::new(base.x + q.x * s, base.y - q.y * s);
            let mut contour: Vec<Pos2> = Vec::new();
            let mut last: Option<Point> = None;
            let flush = |c: &mut Vec<Pos2>| {
                if c.len() > 2 {
                    p.add(egui::Shape::closed_line(
                        std::mem::take(c),
                        egui::Stroke::new(width, color),
                    ));
                }
                c.clear();
            };
            for curve in &o.curves {
                let (start, pts): (Point, Vec<Point>) = match *curve {
                    OutlineCurve::Line(a, b) => (a, vec![b]),
                    OutlineCurve::Quad(a, c, b) => (
                        a,
                        (1..=6)
                            .map(|i| {
                                let t = i as f32 / 6.0;
                                let u = 1.0 - t;
                                Point {
                                    x: u * u * a.x + 2.0 * u * t * c.x + t * t * b.x,
                                    y: u * u * a.y + 2.0 * u * t * c.y + t * t * b.y,
                                }
                            })
                            .collect(),
                    ),
                    OutlineCurve::Cubic(a, c1, c2, b) => (
                        a,
                        (1..=8)
                            .map(|i| {
                                let t = i as f32 / 8.0;
                                let u = 1.0 - t;
                                Point {
                                    x: u * u * u * a.x
                                        + 3.0 * u * u * t * c1.x
                                        + 3.0 * u * t * t * c2.x
                                        + t * t * t * b.x,
                                    y: u * u * u * a.y
                                        + 3.0 * u * u * t * c1.y
                                        + 3.0 * u * t * t * c2.y
                                        + t * t * t * b.y,
                                }
                            })
                            .collect(),
                    ),
                };
                // A curve that doesn't continue the last one starts a new contour.
                if last.is_none_or(|l| (l.x - start.x).abs() > 0.01 || (l.y - start.y).abs() > 0.01)
                {
                    flush(&mut contour);
                    contour.push(at(start));
                }
                contour.extend(pts.iter().map(|q| at(*q)));
                last = pts.last().copied();
            }
            flush(&mut contour);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spaces_letters() {
        assert_eq!(super::spaced("MON"), "M O N");
        for style in super::DayClockStyle::ALL {
            assert!(!super::lines(style, 1.0).is_empty());
        }
    }
}
