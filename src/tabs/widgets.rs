//! Widgets: four tiles. Today (date, weekday, week number and this week),
//! a focus timer, the weather, and system stats.

use std::time::{Duration, Instant};

use eframe::egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2};

use super::at;
use crate::icons::{self, Icon};
use crate::store::Place;
use crate::theme::{self, Palette, fade, mix};
use crate::weather::WeatherCmd;
use crate::{Brim, FocusPhase, settings_win::Page, stats, sys, ui};

impl Brim {
    pub(crate) fn widgets_tab(&mut self, ui: &mut Ui, card: Rect, pal: &Palette) {
        let tiles = [
            Rect::from_min_max(at(card, 15.0, 28.0), at(card, 195.0, 99.0)),
            Rect::from_min_max(at(card, 205.0, 28.0), at(card, 385.0, 99.0)),
            Rect::from_min_max(at(card, 15.0, 108.0), at(card, 195.0, 179.0)),
            Rect::from_min_max(at(card, 205.0, 108.0), at(card, 385.0, 179.0)),
        ];
        let p = ui.painter().clone();
        for t in tiles {
            p.rect_filled(t, 12.0, pal.tile);
        }
        today(ui, tiles[0], pal);
        self.focus_tile(ui, tiles[1], pal);
        self.weather_tile(ui, tiles[2], pal);
        self.stats_tile(ui, tiles[3], pal);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    fn focus_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let o = t.min;
        let c = o + Vec2::new(37.0, 36.0);
        let left = self.focus.left();
        let total = self.focus.total.max(Duration::from_secs(1));
        let frac = left.as_secs_f32() / total.as_secs_f32();
        p.circle_stroke(c, 25.0, Stroke::new(3.0, pal.chip));
        let col = if self.focus.phase == FocusPhase::Break { theme::kind::GREEN } else { pal.accent };
        if self.focus.phase != FocusPhase::Idle && frac > 0.0 {
            let n = (frac * 64.0).ceil() as usize + 1;
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * frac * i as f32 / (n - 1) as f32;
                    c + Vec2::new(a.cos(), a.sin()) * 25.0
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(3.0, col)));
        }
        let secs = left.as_secs();
        p.text(c, Align2::CENTER_CENTER, format!("{:02}:{:02}", secs / 60, secs % 60), theme::mono(11.5), pal.icon_on);
        let ring = ui::hit(ui, Rect::from_center_size(c, Vec2::splat(52.0)), "focus-ring");
        if ring.on_hover_text("Double-click to reset").double_clicked() {
            self.focus.phase = FocusPhase::Idle;
            self.focus.ends = None;
            self.focus.paused = None;
            self.focus.total = Duration::from_secs(self.store.settings.focus_minutes as u64 * 60);
        }

        let s = &self.store.settings;
        let (title, sub) = match self.focus.phase {
            FocusPhase::Break => ("Break", format!("{} min, then back to it", s.break_minutes)),
            _ => ("Focus timer", format!("{} + {} min", s.focus_minutes, s.break_minutes)),
        };
        p.text(o + Vec2::new(72.0, 17.0), Align2::LEFT_CENTER, title, theme::semibold(13.0), pal.text);
        p.text(o + Vec2::new(72.0, 32.0), Align2::LEFT_CENTER, sub, theme::sans(11.0), pal.dim);

        let running = self.focus.running();
        let play = ui::icon_button(ui, o + Vec2::new(82.0, 55.0), 22.0, if running { Icon::Pause } else { Icon::Play }, 10.0, pal.chip_on_text, Some(pal.chip_on), mix(pal.chip_on, Color32::WHITE, 0.5));
        if play.clicked() {
            match (self.focus.phase, running) {
                (FocusPhase::Idle, _) => {
                    self.focus.phase = FocusPhase::Focus;
                    self.focus.total = Duration::from_secs(s.focus_minutes as u64 * 60);
                    self.focus.ends = Some(Instant::now() + self.focus.total);
                    self.focus.paused = None;
                }
                (_, true) => self.focus.paused = Some(self.focus.left()),
                (_, false) => {
                    let left = self.focus.paused.take().unwrap_or(self.focus.total);
                    self.focus.ends = Some(Instant::now() + left);
                }
            }
        }
        for (dx, sign) in [(110.0, -1i64), (136.0, 1)] {
            let r = ui::hit(ui, Rect::from_center_size(o + Vec2::new(dx, 55.0), Vec2::splat(22.0)), ("focus-step", sign));
            p.circle_filled(o + Vec2::new(dx, 55.0), 11.0, if r.hovered() { pal.tile_hover } else { pal.chip });
            p.text(o + Vec2::new(dx, 54.5), Align2::CENTER_CENTER, if sign < 0 { "−" } else { "+" }, theme::semibold(13.0), pal.text);
            if r.clicked() {
                self.step_focus(sign);
            }
        }
    }

    /// −/+: change the session length when idle, or the time left while running.
    fn step_focus(&mut self, sign: i64) {
        if self.focus.phase == FocusPhase::Idle {
            let m = (self.store.settings.focus_minutes as i64 + sign * 5).clamp(5, 90) as u32;
            self.store.settings.focus_minutes = m;
            self.focus.total = Duration::from_secs(m as u64 * 60);
            self.store.save();
            return;
        }
        let left = self.focus.left().as_secs() as i64;
        let new = Duration::from_secs((left + sign * 60).max(1) as u64);
        self.focus.total = self.focus.total.max(new);
        if self.focus.paused.is_some() {
            self.focus.paused = Some(new);
        } else {
            self.focus.ends = Some(Instant::now() + new);
        }
    }

    fn weather_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let o = t.min;
        let Some(place) = self.store.settings.weather_place.clone() else {
            icons::at(&p, Icon::CloudSun, o + Vec2::new(22.0, 22.0), 18.0, pal.text);
            p.text(o + Vec2::new(38.0, 22.0), Align2::LEFT_CENTER, "Weather", theme::semibold(12.5), pal.text);
            let b = Rect::from_min_size(o + Vec2::new(12.0, 40.0), Vec2::new(96.0, 22.0));
            if ui::button(ui, b, "set-place", Some(Icon::Search), "Pick a place", pal.chip, pal.tile_hover, pal.text, theme::medium(11.0), 11.0).clicked() {
                self.settings_open = true;
                self.settings_page = Page::Widgets;
            }
            return;
        };
        let (current, days, error) = {
            let w = self.weather.lock().unwrap();
            (w.current.clone(), w.days.clone(), w.error.clone())
        };
        let Some(c) = current else {
            let msg = error.unwrap_or_else(|| "Getting the weather…".into());
            let g = ui::para(&p, &msg, theme::sans(11.0), pal.dim, t.width() - 24.0, 3);
            p.galley(o + Vec2::new(12.0, 14.0), g, pal.dim);
            return;
        };
        let unit = "°";
        p.text(o + Vec2::new(10.0, 22.0), Align2::LEFT_CENTER, format!("{:.0}{unit}", c.temp), theme::bold(24.0), pal.icon_on);
        icons::at(&p, weather_icon(c.code, c.is_day), o + Vec2::new(t.width() - 24.0, 22.0), 22.0, pal.text);
        p.line_segment([o + Vec2::new(10.0, 44.0), o + Vec2::new(t.width() - 10.0, 44.0)], Stroke::new(1.0, mix(pal.tile, pal.text, 0.12)));
        let (desc, _) = crate::weather::describe(c.code, c.is_day);
        p.text(o + Vec2::new(10.0, 58.0), Align2::LEFT_CENTER, desc, theme::sans(11.0), pal.dim);
        if let Some(d) = days.first() {
            p.text(o + Vec2::new(t.width() - 10.0, 58.0), Align2::RIGHT_CENTER, format!("H {:.0}°  L {:.0}°", d.max, d.min), theme::sans(11.0), pal.dim);
        }
        ui::hit(ui, t, "weather-tile").on_hover_text(format!("{}\nHumidity {:.0}% · Wind {:.0} km/h", place.name, c.humidity, c.wind));
    }

    fn stats_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let o = t.min;
        let s = *self.stats.lock().unwrap();
        let rows = [("CPU", Some(s.cpu)), ("GPU", s.gpu), ("RAM", Some(s.ram))];
        for (i, (label, v)) in rows.iter().enumerate() {
            let y = o.y + 15.0 + i as f32 * 15.0;
            p.text(Pos2::new(o.x + 10.0, y), Align2::LEFT_CENTER, *label, theme::mono(10.0), pal.dim);
            let (x0, x1) = (o.x + 40.0, o.x + 128.0);
            p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(2.0, pal.chip));
            let f = v.unwrap_or(0.0).clamp(0.0, 1.0);
            let xe = x0 + (x1 - x0) * f;
            p.line_segment([Pos2::new(x0, y), Pos2::new(xe, y)], Stroke::new(2.0, pal.accent));
            p.circle_filled(Pos2::new(xe, y), 2.5, pal.accent);
            let text = v.map_or("n/a".to_string(), |v| format!("{:.0}%", v * 100.0));
            p.text(Pos2::new(t.right() - 10.0, y), Align2::RIGHT_CENTER, text, theme::mono(10.5), pal.text);
        }
        let y = o.y + 60.0;
        p.text(Pos2::new(o.x + 10.0, y), Align2::LEFT_CENTER, format!("↓ {}", stats::rate(s.down)), theme::mono(10.0), pal.dim);
        p.text(Pos2::new(o.x + 92.0, y), Align2::LEFT_CENTER, format!("↑ {}", stats::rate(s.up)), theme::mono(10.0), pal.dim);
    }

    pub(crate) fn set_place(&mut self, place: Place) {
        let _ = self.weather_tx.send(WeatherCmd::Refresh(place.clone(), self.store.settings.fahrenheit));
        self.store.settings.weather_place = Some(place);
        self.store.save();
        self.city_query.clear();
        self.weather.lock().unwrap().search_results.clear();
    }
}

fn today(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let o = t.min;
    let now = sys::local_time();
    let (y, m, d) = (now.wYear as i32, now.wMonth as u32, now.wDay as u32);
    const DAYS: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let dow = weekday(y, m, d); // 0 = Monday
    let num = d.to_string();
    let nw = ui::text_width(p, &num, theme::bold(26.0));
    p.text(o + Vec2::new(12.0, 21.0), Align2::LEFT_CENTER, &num, theme::bold(26.0), pal.icon_on);
    p.text(o + Vec2::new(18.0 + nw, 15.0), Align2::LEFT_CENTER, DAYS[dow as usize], theme::semibold(10.5), pal.accent);
    p.text(o + Vec2::new(18.0 + nw, 27.0), Align2::LEFT_CENTER, MONTHS[(m - 1) as usize], theme::semibold(10.5), pal.dim);
    p.text(Pos2::new(t.right() - 12.0, o.y + 15.0), Align2::RIGHT_CENTER, format!("Week {}", iso_week(y, m, d)), theme::sans(10.5), pal.dim);
    // This week, Monday to Sunday.
    let today_n = days_from_civil(y, m, d);
    for i in 0..7 {
        let x = o.x + 23.0 + i as f32 * 22.4;
        let (_, _, dd) = civil_from_days(today_n - dow as i64 + i);
        if i == dow as i64 {
            p.rect_filled(Rect::from_center_size(Pos2::new(x, o.y + 51.0), Vec2::new(18.0, 30.0)), 6.0, mix(pal.tile, pal.accent, 0.38));
        }
        let col = if i == dow as i64 { pal.icon_on } else { pal.dim };
        p.text(Pos2::new(x, o.y + 44.0), Align2::CENTER_CENTER, &"MTWTFSS"[i as usize..i as usize + 1], theme::mono(9.5), fade(col, 0.85));
        p.text(Pos2::new(x, o.y + 58.0), Align2::CENTER_CENTER, dd.to_string(), theme::medium(11.0), if i == dow as i64 { pal.icon_on } else { pal.text });
    }
}

/// Days since 1970-01-01 (proleptic Gregorian).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = (yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as i32;
    (y, m, d)
}

/// 0 = Monday … 6 = Sunday.
fn weekday(y: i32, m: u32, d: u32) -> i64 {
    (days_from_civil(y, m, d) + 3).rem_euclid(7)
}

fn iso_week(y: i32, m: u32, d: u32) -> u32 {
    let n = days_from_civil(y, m, d);
    // The Thursday of this week decides the year the week belongs to.
    let thursday = n - weekday(y, m, d) + 3;
    let (ty, _, _) = civil_from_days(thursday);
    ((thursday - days_from_civil(ty, 1, 1)) / 7 + 1) as u32
}

fn weather_icon(code: i64, is_day: bool) -> Icon {
    match code {
        0 if is_day => Icon::Sun,
        0 | 1 | 2 => Icon::CloudSun,
        45 | 48 => Icon::Fog,
        51..=67 | 80..=82 => Icon::Rain,
        71..=77 | 85 | 86 => Icon::Snow,
        95..=99 => Icon::Storm,
        _ => Icon::Cloud,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_maths() {
        assert_eq!(weekday(2026, 12, 5), 5); // a Saturday
        assert_eq!(iso_week(2026, 12, 5), 49);
        assert_eq!(iso_week(2021, 1, 3), 53);
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
    }
}
