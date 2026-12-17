//! The Widgets tab's catalogue: any four of these fill its 2×2 grid.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use serde::{Deserialize, Serialize};

use super::widgets::{days_from_civil, weekday};
use crate::icons::{self, Icon};
use crate::images::Source;
use crate::media::MediaCmd;
use crate::store::Todo;
use crate::theme::{self, Palette, fade, mix};
use crate::{Brim, hw, sys, ui};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Widget {
    Today,
    Focus,
    Weather,
    Stats,
    Clock,
    AnalogClock,
    Todo,
    Note,
    Countdown,
    Progress,
    Battery,
    SunMoon,
    MusicCover,
    Photos,
    Calculator,
    Ping,
    Website,
    Air,
    Record,
    Currency,
    ScreenTime,
    Agenda,
    PlainWeather,
    DayClock,
    PlayTime,
    Batteries,
    Prices,
}

impl Widget {
    pub const ALL: [Widget; 27] = [
        Self::Today,
        Self::Focus,
        Self::Weather,
        Self::Stats,
        Self::Clock,
        Self::AnalogClock,
        Self::Todo,
        Self::Note,
        Self::Countdown,
        Self::Progress,
        Self::Battery,
        Self::SunMoon,
        Self::MusicCover,
        Self::Photos,
        Self::Record,
        Self::Currency,
        Self::ScreenTime,
        Self::Agenda,
        Self::PlainWeather,
        Self::DayClock,
        Self::PlayTime,
        Self::Batteries,
        Self::Prices,
        Self::Calculator,
        Self::Ping,
        Self::Website,
        Self::Air,
    ];

    /// Name and one line about it, for Settings.
    pub fn about(self) -> (&'static str, &'static str) {
        match self {
            Self::Today => ("Today", "The date, the week number and this week."),
            Self::Focus => ("Focus timer", "A Pomodoro timer you start on the island."),
            Self::Weather => ("Weather", "Now, and today's high and low."),
            Self::Stats => ("System stats", "CPU, GPU and memory as they move."),
            Self::Clock => ("Clock", "The time in big digits, with the day."),
            Self::AnalogClock => ("Analog clock", "A plain clock face with two hands."),
            Self::Todo => ("To do", "A short list you tick off."),
            Self::Note => ("Note", "A sticky note. Click it to write."),
            Self::Countdown => ("Countdown", "Days left until a date you set."),
            Self::Progress => (
                "Progress",
                "How much of today, the week, the month and the year has gone.",
            ),
            Self::Battery => ("Battery", "This PC's charge and whether it's plugged in."),
            Self::SunMoon => (
                "Sun and moon",
                "Sunrise, sunset, daylight and tonight's moon, for your weather place.",
            ),
            Self::MusicCover => (
                "Music cover",
                "The song playing as its cover, with play and skip.",
            ),
            Self::Photos => ("Photos", "Your pictures, a new one every half minute."),
            Self::PlainWeather => (
                "Plain weather",
                "The temperature, the sky and today's high and low, in words.",
            ),
            Self::DayClock => (
                "Day clock",
                "The weekday in spaced capitals, with the date and time.",
            ),
            Self::Prices => (
                "Prices",
                "Up to three stocks, coins or currency pairs, and how they've moved today.",
            ),
            Self::Batteries => (
                "Batteries",
                "This PC, headphones, mouse and more: whatever reports its charge.",
            ),
            Self::PlayTime => (
                "Play time",
                "How long you've played full-screen games today, counted on your PC only.",
            ),
            Self::Agenda => (
                "Up next",
                "What's left on today's calendar, from a calendar address you add.",
            ),
            Self::ScreenTime => (
                "Screen time",
                "How long you've used this PC today, and the apps you used most. Counted here, kept here.",
            ),
            Self::Currency => (
                "Currency rates",
                "Up to three exchange rates you pick, updated daily.",
            ),
            Self::Record => (
                "Spinning record",
                "The song playing as a record that turns while it plays.",
            ),
            Self::Calculator => (
                "Calculator",
                "Type a sum; Enter keeps the answer to go on from.",
            ),
            Self::Ping => (
                "Ping",
                "How quickly the internet answers, and the last two minutes.",
            ),
            Self::Website => (
                "Website check",
                "Whether a site you set is up, and how fast it answers.",
            ),
            Self::Air => (
                "Air quality",
                "The European air quality index and fine dust, for your weather place.",
            ),
        }
    }
}

/// Cities for the world clock, each with its Windows time zone.
pub const CITIES: [(&str, &str); 40] = [
    ("Anchorage", "Alaskan Standard Time"),
    ("Auckland", "New Zealand Standard Time"),
    ("Bangkok", "SE Asia Standard Time"),
    ("Berlin", "W. Europe Standard Time"),
    ("Buenos Aires", "Argentina Standard Time"),
    ("Cairo", "Egypt Standard Time"),
    ("Chicago", "Central Standard Time"),
    ("Delhi", "India Standard Time"),
    ("Denver", "Mountain Standard Time"),
    ("Dhaka", "Bangladesh Standard Time"),
    ("Dubai", "Arabian Standard Time"),
    ("Hanoi", "SE Asia Standard Time"),
    ("Ho Chi Minh City", "SE Asia Standard Time"),
    ("Hong Kong", "China Standard Time"),
    ("Honolulu", "Hawaiian Standard Time"),
    ("Istanbul", "Turkey Standard Time"),
    ("Jakarta", "SE Asia Standard Time"),
    ("Johannesburg", "South Africa Standard Time"),
    ("Karachi", "Pakistan Standard Time"),
    ("Lagos", "W. Central Africa Standard Time"),
    ("London", "GMT Standard Time"),
    ("Los Angeles", "Pacific Standard Time"),
    ("Madrid", "Romance Standard Time"),
    ("Manila", "Singapore Standard Time"),
    ("Mexico City", "Central Standard Time (Mexico)"),
    ("Moscow", "Russian Standard Time"),
    ("Mumbai", "India Standard Time"),
    ("Nairobi", "E. Africa Standard Time"),
    ("New York", "Eastern Standard Time"),
    ("Paris", "Romance Standard Time"),
    ("Reykjavik", "Greenwich Standard Time"),
    ("Rome", "W. Europe Standard Time"),
    ("São Paulo", "E. South America Standard Time"),
    ("Seoul", "Korea Standard Time"),
    ("Shanghai", "China Standard Time"),
    ("Singapore", "Singapore Standard Time"),
    ("Sydney", "AUS Eastern Standard Time"),
    ("Taipei", "Taipei Standard Time"),
    ("Tokyo", "Tokyo Standard Time"),
    ("Toronto", "Eastern Standard Time"),
];

/// A calculator answer: up to 8 decimals, trailing zeros gone, thousands spaced.
fn number(v: f64) -> String {
    if v.abs() >= 1e15 {
        return format!("{v:e}");
    }
    let s = format!("{:.8}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (int, frac) = s.split_once('.').map_or((s, None), |(i, f)| (i, Some(f)));
    let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    let out = format!(
        "{sign}{grouped}{}",
        frac.map(|f| format!(".{f}")).unwrap_or_default()
    );
    if out == "-0" { "0".into() } else { out }
}

fn ping_tile(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let pings: Vec<Option<u32>> =
        crate::probe::with(0, ui.ctx(), |pr| pr.pings.iter().copied().collect());
    p.text(
        t.min + Vec2::new(12.0, 13.0),
        Align2::LEFT_CENTER,
        "Ping",
        theme::semibold(11.0),
        pal.dim,
    );
    let last = pings.last().copied();
    let (big, color) = match last {
        None => ("…".to_string(), pal.dim),
        Some(None) => (crate::i18n::tr("Offline").to_string(), theme::kind::RED),
        Some(Some(ms)) => (format!("{ms} ms"), pal.icon_on),
    };
    p.text(
        t.min + Vec2::new(12.0, 42.0),
        Align2::LEFT_CENTER,
        big,
        theme::bold(20.0),
        color,
    );
    // The last two minutes as bars, a miss as a red stub.
    let area = Rect::from_min_max(
        Pos2::new(t.left() + 96.0, t.top() + 22.0),
        Pos2::new(t.right() - 12.0, t.bottom() - 12.0),
    );
    let top = pings.iter().flatten().copied().max().unwrap_or(1).max(40) as f32;
    let w = area.width() / 24.0;
    for (i, v) in pings.iter().enumerate() {
        let x = area.left() + (24 - pings.len() + i) as f32 * w;
        let (h, c) = match v {
            Some(ms) => (
                (*ms as f32 / top).clamp(0.08, 1.0) * area.height(),
                fade(pal.icon_on, 0.75),
            ),
            None => (3.0, theme::kind::RED),
        };
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(x + 0.5, area.bottom() - h),
                Pos2::new(x + w - 0.5, area.bottom()),
            ),
            1.0,
            c,
        );
    }
    if let Some(ok) = pings.iter().flatten().copied().reduce(u32::max) {
        p.text(
            Pos2::new(t.left() + 12.0, t.bottom() - 10.0),
            Align2::LEFT_CENTER,
            crate::i18n::trf("peak {} ms", &[&(ok)]),
            theme::sans(9.0),
            pal.faint,
        );
    }
    ui.ctx().request_repaint_after(Duration::from_secs(5));
}

fn day_clock_tile(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let now = sys::local_time();
    const DAYS: [&str; 7] = [
        "MONDAY",
        "TUESDAY",
        "WEDNESDAY",
        "THURSDAY",
        "FRIDAY",
        "SATURDAY",
        "SUNDAY",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let day = crate::i18n::tr(
        DAYS[weekday(now.wYear as i32, now.wMonth as u32, now.wDay as u32) as usize],
    );
    // Spaced capitals, fitted to the tile.
    let spaced: String = day
        .chars()
        .map(|c| c.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let size = ((t.width() - 24.0) / (spaced.chars().count() as f32 * 0.62)).clamp(10.0, 18.0);
    p.text(
        Pos2::new(t.center().x, t.top() + 28.0),
        Align2::CENTER_CENTER,
        spaced,
        theme::bold(size),
        pal.icon_on,
    );
    let line = format!(
        "{} {} · {}",
        now.wDay,
        crate::i18n::tr(MONTHS[(now.wMonth as usize).clamp(1, 12) - 1]),
        sys::clock_text(now.wHour, now.wMinute)
    );
    p.text(
        Pos2::new(t.center().x, t.top() + 50.0),
        Align2::CENTER_CENTER,
        line,
        theme::medium(10.5),
        pal.dim,
    );
    ui.ctx().request_repaint_after(Duration::from_secs(5));
}

fn batteries(ui: &Ui, t: Rect, pal: &Palette, devices: &[(String, u8)]) {
    let p = ui.painter();
    let pc = hw::battery();
    let mut rows: Vec<(String, u8, bool)> = Vec::new();
    if pc.present {
        rows.push((crate::i18n::tr("This PC").into(), pc.percent, pc.charging));
    }
    rows.extend(devices.iter().map(|(n, pct)| (n.clone(), *pct, false)));
    if rows.is_empty() {
        p.text(
            t.min + Vec2::new(12.0, 13.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Batteries"),
            theme::semibold(11.0),
            pal.dim,
        );
        ui::text(
            p,
            t.min + Vec2::new(12.0, 44.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Nothing here reports a charge"),
            theme::sans(10.5),
            pal.dim,
            t.width() - 24.0,
        );
        return;
    }
    let n = rows.len().min(3);
    for (i, (name, pct, charging)) in rows.iter().take(3).enumerate() {
        let y = t.top() + t.height() * (i as f32 + 0.5) / n as f32;
        let low = *pct <= 20 && !charging;
        let color = if *charging {
            theme::kind::GREEN
        } else if low {
            theme::kind::RED
        } else {
            pal.icon_on
        };
        ui::text(
            p,
            Pos2::new(t.left() + 12.0, y - 5.0),
            Align2::LEFT_CENTER,
            name,
            theme::medium(10.5),
            pal.text,
            t.width() - 70.0,
        );
        p.text(
            Pos2::new(t.right() - 12.0, y - 5.0),
            Align2::RIGHT_CENTER,
            format!("{pct}%{}", if *charging { " ⚡" } else { "" }),
            theme::semibold(10.5),
            color,
        );
        let bar = Rect::from_min_size(
            Pos2::new(t.left() + 12.0, y + 4.0),
            Vec2::new(t.width() - 24.0, 3.0),
        );
        p.rect_filled(bar, 1.5, pal.chip);
        p.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(bar.width() * *pct as f32 / 100.0, 3.0)),
            1.5,
            color,
        );
    }
    ui.ctx().request_repaint_after(Duration::from_secs(15));
}

fn play_time(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let day = crate::screentime::today();
    p.text(
        t.min + Vec2::new(12.0, 13.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Play time"),
        theme::semibold(11.0),
        pal.dim,
    );
    let total: u64 = day.games.iter().map(|g| g.1).sum();
    let big = if total == 0 {
        crate::i18n::tr("No games yet").to_string()
    } else {
        crate::screentime::span(total)
    };
    p.text(
        t.min + Vec2::new(12.0, 36.0),
        Align2::LEFT_CENTER,
        big,
        theme::bold(16.0),
        pal.icon_on,
    );
    let line = day
        .games
        .iter()
        .take(2)
        .map(|(g, s)| format!("{g} {}", crate::screentime::span(*s)))
        .collect::<Vec<_>>()
        .join(" · ");
    ui::text(
        p,
        Pos2::new(t.left() + 12.0, t.bottom() - 11.0),
        Align2::LEFT_CENTER,
        &line,
        theme::sans(9.5),
        pal.dim,
        t.width() - 24.0,
    );
    ui.ctx().request_repaint_after(Duration::from_secs(10));
}

fn screen_time(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let day = crate::screentime::today();
    p.text(
        t.min + Vec2::new(12.0, 13.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Screen time"),
        theme::semibold(11.0),
        pal.dim,
    );
    p.text(
        t.min + Vec2::new(12.0, 34.0),
        Align2::LEFT_CENTER,
        crate::screentime::span(day.secs),
        theme::bold(16.0),
        pal.icon_on,
    );
    // The top three apps as one bar, the rest grey.
    let bar = Rect::from_min_size(
        t.min + Vec2::new(12.0, 49.0),
        Vec2::new(t.width() - 24.0, 5.0),
    );
    p.rect_filled(bar, 2.5, pal.chip);
    let colors = [pal.accent, theme::kind::BLUE, theme::kind::ORANGE];
    let mut x = bar.left();
    let mut legend = Vec::new();
    for (i, (app, secs)) in day.apps.iter().take(3).enumerate() {
        let w = bar.width() * *secs as f32 / day.secs.max(1) as f32;
        p.rect_filled(
            Rect::from_min_size(Pos2::new(x, bar.top()), Vec2::new(w, bar.height())),
            2.5,
            colors[i],
        );
        x += w;
        legend.push(app.clone());
    }
    let line = if legend.is_empty() {
        crate::i18n::tr("Counting from now").to_string()
    } else {
        legend.join(" · ")
    };
    ui::text(
        p,
        Pos2::new(t.left() + 12.0, t.bottom() - 9.0),
        Align2::LEFT_CENTER,
        &line,
        theme::sans(9.5),
        pal.dim,
        t.width() - 24.0,
    );
    ui.ctx().request_repaint_after(Duration::from_secs(10));
}

/// The rest of today's events as (time, title): all-day ones first, then by time,
/// keeping one that started under half an hour ago.
fn upcoming(events: &[crate::ics::Event]) -> Vec<(String, String)> {
    let now = sys::local_time();
    let today = (now.wYear as i32, now.wMonth as u32, now.wDay as u32);
    let minute = now.wHour as u32 * 60 + now.wMinute as u32;
    let mut left: Vec<&crate::ics::Event> = events
        .iter()
        .filter(|e| {
            (e.start.0, e.start.1, e.start.2) == today && e.start.3.is_none_or(|m| m + 30 > minute)
        })
        .collect();
    left.sort_by_key(|e| e.start.3.map_or(0, |m| m + 1));
    left.iter()
        .map(|e| {
            (
                e.start
                    .3
                    .map_or(crate::i18n::tr("All day").to_string(), |m| {
                        sys::clock_text((m / 60) as u16, (m % 60) as u16)
                    }),
                e.title.clone(),
            )
        })
        .collect()
}

/// A round crop of a (square-ish) picture, turned by `angle`: the record's label.
fn turned_disc(p: &egui::Painter, tex: egui::TextureId, c: Pos2, r: f32, angle: f32) {
    let mut mesh = egui::Mesh::with_texture(tex);
    mesh.colored_vertex(c, Color32::WHITE);
    mesh.vertices[0].uv = Pos2::new(0.5, 0.5);
    const N: u32 = 48;
    for i in 0..=N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let at = c + Vec2::angled(a) * r;
        let uv = Pos2::new(0.5, 0.5) + Vec2::angled(a - angle) * 0.5;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: at,
            uv,
            color: Color32::WHITE,
        });
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    p.add(mesh);
}

/// "+2h", "-5h30", or "same time" against this PC.
fn offset_text(mins: i64) -> String {
    if mins == 0 {
        return crate::i18n::tr("same time").into();
    }
    let sign = if mins > 0 { '+' } else { '-' };
    let m = mins.abs();
    if m % 60 == 0 {
        format!("{sign}{}h", m / 60)
    } else {
        format!("{sign}{}h{:02}", m / 60, m % 60)
    }
}

/// Minutes east of UTC on this PC right now.
pub(crate) fn utc_offset_minutes() -> i64 {
    let (l, u) = (sys::local_time(), unsafe {
        windows::Win32::System::SystemInformation::GetSystemTime()
    });
    let mins = |t: &windows::Win32::Foundation::SYSTEMTIME| {
        days_from_civil(t.wYear as i32, t.wMonth as u32, t.wDay as u32) * 1440
            + t.wHour as i64 * 60
            + t.wMinute as i64
    };
    mins(&l) - mins(&u)
}

/// Sunrise and sunset as local hours (0..24) on the given day, or None in polar
/// day or night. NOAA's simplified solar equations, good to a minute or two.
pub fn sun_times(
    lat: f64,
    lon: f64,
    y: i32,
    m: u32,
    d: u32,
    offset_hours: f64,
) -> Option<(f64, f64)> {
    let n = (days_from_civil(y, m, d) - days_from_civil(y, 1, 1) + 1) as f64;
    let g = std::f64::consts::TAU / 365.0 * (n - 1.0);
    let eqtime = 229.18
        * (0.000075 + 0.001868 * g.cos()
            - 0.032077 * g.sin()
            - 0.014615 * (2.0 * g).cos()
            - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let lat = lat.to_radians();
    let cos_ha = (90.833f64.to_radians().cos() / (lat.cos() * decl.cos())) - lat.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha = cos_ha.acos().to_degrees();
    let noon = 720.0 - 4.0 * lon - eqtime; // minutes, UTC
    let local = |mins: f64| (mins / 60.0 + offset_hours).rem_euclid(24.0);
    Some((local(noon - 4.0 * ha), local(noon + 4.0 * ha)))
}

/// 0 = new, 0.5 = full; from a known new moon (6 Jan 2000, 18:14 UTC).
pub fn moon_age(days_since_1970: f64) -> f64 {
    let since = days_since_1970 - (days_from_civil(2000, 1, 6) as f64 + 18.23 / 24.0);
    (since / 29.530_588).rem_euclid(1.0)
}

fn moon_name(age: f64) -> &'static str {
    match (age * 8.0).round() as u32 % 8 {
        0 => crate::i18n::tr("New moon"),
        1 => crate::i18n::tr("Waxing crescent"),
        2 => crate::i18n::tr("First quarter"),
        3 => crate::i18n::tr("Waxing gibbous"),
        4 => crate::i18n::tr("Full moon"),
        5 => crate::i18n::tr("Waning gibbous"),
        6 => crate::i18n::tr("Last quarter"),
        _ => crate::i18n::tr("Waning crescent"),
    }
}

fn hm(hours: f64) -> String {
    let mins = (hours * 60.0).round() as u16 % 1440;
    sys::clock_text(mins / 60, mins % 60)
}

/// Pictures for the Photos widget, found once on a worker.
#[derive(Default)]
pub struct PhotoShelf {
    pub found: Arc<Mutex<Option<Vec<PathBuf>>>>,
    pub shown: Option<(PathBuf, Instant)>,
    folder: String,
}

impl PhotoShelf {
    fn next(&mut self, folder: &str) -> Option<PathBuf> {
        // A new folder: look again.
        if self.folder != folder {
            self.folder = folder.to_string();
            *self.found.lock().unwrap() = None;
            self.shown = None;
        }
        let folder = folder.to_string();
        let mut found = self.found.lock().unwrap();
        if found.is_none() {
            *found = Some(Vec::new());
            let out = self.found.clone();
            std::thread::spawn(move || {
                let mut all = Vec::new();
                let dir = if folder.trim().is_empty() {
                    sys::pictures_dir()
                } else {
                    PathBuf::from(folder.trim())
                };
                collect_pictures(&dir, 3, &mut all);
                *out.lock().unwrap() = Some(all);
            });
        }
        let list = found.as_ref()?;
        let due = self
            .shown
            .as_ref()
            .is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(30));
        if due && !list.is_empty() {
            let pick = list[(crate::store::now_secs() as usize / 30) % list.len()].clone();
            self.shown = Some((pick, Instant::now()));
        }
        self.shown.as_ref().map(|s| s.0.clone())
    }
}

fn collect_pictures(dir: &std::path::Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        if out.len() >= 2000 {
            return;
        }
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                collect_pictures(&p, depth - 1, out);
            }
        } else if p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| ["jpg", "jpeg", "png"].contains(&x.to_ascii_lowercase().as_str()))
        {
            out.push(p);
        }
    }
}

impl Brim {
    pub(crate) fn tile(&mut self, ui: &mut Ui, w: Widget, t: Rect, pal: &Palette) {
        match w {
            Widget::Today => {
                let events = self.todays_events(ui.ctx());
                super::widgets::today(ui, t, pal, &events)
            }
            Widget::Focus => self.focus_tile(ui, t, pal),
            Widget::Weather => self.weather_tile(ui, t, pal),
            Widget::Stats => self.stats_tile(ui, t, pal),
            Widget::Clock => clock(ui, t, pal, &self.store.settings.world_cities),
            Widget::AnalogClock => analog(ui, t, pal),
            Widget::Todo => self.todo_tile(ui, t, pal),
            Widget::Note => self.note_tile(ui, t, pal),
            Widget::Countdown => self.countdown_tile(ui, t, pal),
            Widget::Progress => progress(ui, t, pal),
            Widget::Battery => battery(ui, t, pal),
            Widget::SunMoon => self.sun_tile(ui, t, pal),
            Widget::MusicCover => self.cover_tile(ui, t, pal),
            Widget::Photos => self.photo_tile(ui, t, pal),
            Widget::Record => self.record_tile(ui, t, pal),
            Widget::Currency => self.currency_tile(ui, t, pal),
            Widget::ScreenTime => screen_time(ui, t, pal),
            Widget::Agenda => self.agenda_tile(ui, t, pal),
            Widget::PlainWeather => self.plain_weather(ui, t, pal),
            Widget::DayClock => day_clock_tile(ui, t, pal),
            Widget::PlayTime => play_time(ui, t, pal),
            Widget::Prices => self.prices_tile(ui, t, pal),
            Widget::Batteries => {
                let devices = self
                    .watch
                    .devices
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_default();
                batteries(ui, t, pal, &devices)
            }
            Widget::Calculator => self.calc_tile(ui, t, pal),
            Widget::Ping => {
                let to = self.store.settings.ping_to.clone();
                crate::probe::with(0, ui.ctx(), |pr| pr.ping_to = to);
                ping_tile(ui, t, pal)
            }
            Widget::Website => self.site_tile(ui, t, pal),
            Widget::Air => self.air_tile(ui, t, pal),
        }
    }

    fn calc_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let field = Rect::from_min_max(
            t.min + Vec2::new(8.0, 8.0),
            Pos2::new(t.right() - 8.0, t.top() + 32.0),
        );
        p.rect_filled(field, 6.0, pal.chip);
        let mut child = ui.new_child(UiBuilder::new().max_rect(field.shrink2(Vec2::new(7.0, 4.0))));
        let r = child.add(
            egui::TextEdit::singleline(&mut self.calc)
                .frame(egui::Frame::NONE)
                .hint_text("12 × 4 + 7")
                .font(theme::mono(12.0))
                .text_color(pal.text)
                .desired_width(field.width() - 14.0),
        );
        let answer = crate::probe::calc(&self.calc);
        let shown = answer.map(number);
        if r.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some(a) = &shown
        {
            self.calc = a.replace(' ', "");
        }
        let (text, color) = match (&shown, self.calc.trim().is_empty()) {
            (_, true) => ("0".to_string(), pal.faint),
            (Some(a), _) => (format!("= {a}"), pal.icon_on),
            (None, _) => ("…".to_string(), pal.faint),
        };
        ui::text(
            &p,
            Pos2::new(t.right() - 12.0, t.bottom() - 19.0),
            Align2::RIGHT_CENTER,
            &text,
            theme::bold(20.0),
            color,
            t.width() - 24.0,
        );
    }

    fn site_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let site = self.store.settings.site_check.trim().to_string();
        let state = crate::probe::with(1, ui.ctx(), |pr| {
            pr.site = site.clone();
            pr.site_state.clone().filter(|s| s.0 == site).map(|s| s.1)
        });
        let hosts: Vec<String> = site
            .split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .take(3)
            .map(crate::probe::host_of)
            .collect();
        if hosts.is_empty() {
            p.text(
                t.min + Vec2::new(12.0, 15.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Website check"),
                theme::semibold(11.0),
                pal.text,
            );
            ui::text(
                p,
                t.min + Vec2::new(12.0, 44.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr("Set sites in Settings → Widgets"),
                theme::sans(10.5),
                pal.dim,
                t.width() - 24.0,
            );
            return;
        }
        let one = hosts.len() == 1;
        for (i, host) in hosts.iter().enumerate() {
            let answer = state
                .as_ref()
                .and_then(|list| list.iter().find(|x| &x.0 == host))
                .map(|x| &x.1);
            let (dot, line) = match answer {
                None => (pal.faint, crate::i18n::tr("Checking…").to_string()),
                Some(Ok((code, ms))) if *code < 400 => (theme::kind::GREEN, format!("{ms} ms")),
                Some(Ok((code, _))) => (theme::kind::ORANGE, format!("{code}")),
                Some(Err(e)) => (
                    theme::kind::RED,
                    if one {
                        crate::i18n::trf("Down · {}", &[&(e)])
                    } else {
                        crate::i18n::tr("Down").into()
                    },
                ),
            };
            if one {
                // One site: its name big, the answer under it.
                p.circle_filled(t.min + Vec2::new(17.0, 20.0), 4.0, dot);
                ui::text(
                    p,
                    t.min + Vec2::new(28.0, 20.0),
                    Align2::LEFT_CENTER,
                    host,
                    theme::semibold(12.0),
                    pal.icon_on,
                    t.width() - 40.0,
                );
                let line = if line.ends_with(" ms") {
                    format!("Up · {line}")
                } else if line.len() == 3 {
                    crate::i18n::trf("Answers {}", &[&(line)])
                } else {
                    line
                };
                ui::text(
                    p,
                    t.min + Vec2::new(12.0, 48.0),
                    Align2::LEFT_CENTER,
                    &line,
                    theme::medium(11.0),
                    pal.text,
                    t.width() - 24.0,
                );
            } else {
                let y = t.top() + t.height() * (i as f32 + 0.5) / hosts.len() as f32;
                p.circle_filled(Pos2::new(t.left() + 15.0, y), 3.5, dot);
                ui::text(
                    p,
                    Pos2::new(t.left() + 25.0, y),
                    Align2::LEFT_CENTER,
                    host,
                    theme::medium(10.5),
                    pal.text,
                    t.width() - 90.0,
                );
                p.text(
                    Pos2::new(t.right() - 12.0, y),
                    Align2::RIGHT_CENTER,
                    line,
                    theme::semibold(10.5),
                    pal.icon_on,
                );
            }
        }
    }

    fn air_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let at = self
            .store
            .settings
            .weather_place
            .as_ref()
            .map(|pl| (pl.lat, pl.lon));
        let air = crate::probe::with(2, ui.ctx(), |pr| {
            pr.air_at = at;
            pr.air.clone().filter(|a| Some(a.0) == at).map(|a| a.1)
        });
        p.text(
            t.min + Vec2::new(12.0, 13.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Air quality"),
            theme::semibold(11.0),
            pal.dim,
        );
        match (at, air) {
            (None, _) => {
                ui::text(
                    p,
                    t.min + Vec2::new(12.0, 44.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr("Pick a weather place first"),
                    theme::sans(10.5),
                    pal.dim,
                    t.width() - 24.0,
                );
            }
            (_, None) => {
                p.text(
                    t.min + Vec2::new(12.0, 44.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr("Reading…"),
                    theme::sans(10.5),
                    pal.dim,
                );
            }
            (_, Some(Err(e))) => {
                ui::text(
                    p,
                    t.min + Vec2::new(12.0, 44.0),
                    Align2::LEFT_CENTER,
                    &e,
                    theme::sans(10.5),
                    pal.dim,
                    t.width() - 24.0,
                );
            }
            (_, Some(Ok((aqi, pm)))) => {
                // Green through yellow and orange to red, as the bands get worse.
                let band = [
                    theme::kind::GREEN,
                    theme::kind::GREEN,
                    Color32::from_rgb(240, 200, 60),
                    theme::kind::ORANGE,
                    theme::kind::RED,
                    theme::kind::RED,
                ][match aqi {
                    0..=50 => 0,
                    51..=100 => 2,
                    101..=150 => 3,
                    _ => 4,
                }];
                p.text(
                    t.min + Vec2::new(12.0, 43.0),
                    Align2::LEFT_CENTER,
                    aqi.to_string(),
                    theme::bold(26.0),
                    pal.icon_on,
                );
                p.circle_filled(t.min + Vec2::new(t.width() - 16.0, 13.0), 4.0, band);
                p.text(
                    Pos2::new(t.right() - 12.0, t.top() + 37.0),
                    Align2::RIGHT_CENTER,
                    crate::probe::aqi_label(aqi),
                    theme::semibold(11.5),
                    pal.text,
                );
                p.text(
                    Pos2::new(t.right() - 12.0, t.top() + 54.0),
                    Align2::RIGHT_CENTER,
                    format!("PM2.5 {pm:.0} µg/m³"),
                    theme::sans(9.5),
                    pal.dim,
                );
            }
        }
    }

    fn todo_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let left = self.store.todos.iter().filter(|x| !x.done).count();
        p.text(
            t.min + Vec2::new(12.0, 13.0),
            Align2::LEFT_CENTER,
            format!("To do · {left}"),
            theme::semibold(11.0),
            pal.text,
        );
        if let Some(mut text) = self.todo_draft.take() {
            let field =
                Rect::from_min_max(t.min + Vec2::new(8.0, 24.0), t.max - Vec2::new(8.0, 22.0));
            p.rect_stroke(field, 6.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
            let mut child =
                ui.new_child(UiBuilder::new().max_rect(field.shrink2(Vec2::new(6.0, 3.0))));
            let r = child.add(
                egui::TextEdit::singleline(&mut text)
                    .frame(egui::Frame::NONE)
                    .hint_text(crate::i18n::tr("Something to do, then Enter"))
                    .font(theme::sans(11.5))
                    .text_color(pal.text)
                    .desired_width(field.width() - 12.0),
            );
            // Enter is read directly: the box gives up focus on it, and lost_focus only shows a frame later.
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if !text.trim().is_empty() {
                    self.store.todos.push(Todo {
                        text: text.trim().to_string(),
                        done: false,
                    });
                    self.store.save();
                }
            } else if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !r.clicked_elsewhere() {
                r.request_focus();
                self.todo_draft = Some(text);
            }
            return;
        }
        if ui::icon_button(
            ui,
            Pos2::new(t.right() - 14.0, t.top() + 13.0),
            18.0,
            Icon::Plus,
            10.0,
            pal.text,
            None,
            pal.tile_hover,
        )
        .on_hover_text("Add")
        .clicked()
        {
            self.todo_draft = Some(String::new());
        }
        // Open items first; right-click one to remove it.
        let mut order: Vec<usize> = (0..self.store.todos.len()).collect();
        order.sort_by_key(|&i| self.store.todos[i].done);
        let (mut toggle, mut remove) = (None, None);
        for (row, &i) in order.iter().take(3).enumerate() {
            let item = &self.store.todos[i];
            let r = Rect::from_min_size(
                t.min + Vec2::new(8.0, 24.0 + row as f32 * 15.5),
                Vec2::new(t.width() - 16.0, 15.0),
            );
            let h = ui::hit(ui, r, ("todo", i));
            let c = Pos2::new(r.left() + 6.0, r.center().y);
            if item.done {
                p.circle_filled(c, 5.0, pal.accent);
            } else {
                p.circle_stroke(c, 4.5, Stroke::new(1.2, pal.dim));
            }
            ui::text(
                &p,
                Pos2::new(r.left() + 16.0, r.center().y),
                Align2::LEFT_CENTER,
                &item.text,
                theme::sans(11.0),
                if item.done { pal.faint } else { pal.text },
                r.width() - 18.0,
            );
            if h.clicked() {
                toggle = Some(i);
            } else if h.secondary_clicked() {
                remove = Some(i);
            }
        }
        if self.store.todos.is_empty() {
            p.text(
                t.center() + Vec2::new(0.0, 8.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Nothing yet. Press + to add."),
                theme::sans(10.5),
                pal.dim,
            );
        }
        if let Some(i) = toggle {
            self.store.todos[i].done = !self.store.todos[i].done;
            self.store.save();
        } else if let Some(i) = remove {
            self.store.todos.remove(i);
            self.store.save();
        }
    }

    fn note_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        p.rect_filled(
            t,
            12.0,
            mix(pal.tile, Color32::from_rgb(255, 214, 102), 0.16),
        );
        let inner = t.shrink2(Vec2::new(12.0, 9.0));
        if self.note_editing {
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
            let r = child.add(
                egui::TextEdit::multiline(&mut self.store.note)
                    .frame(egui::Frame::NONE)
                    .font(theme::sans(11.5))
                    .text_color(pal.text)
                    .desired_width(inner.width())
                    .desired_rows(3),
            );
            if !r.has_focus() && !r.gained_focus() && self.note_focused {
                self.note_editing = false;
                self.store.save();
            }
            if !self.note_focused {
                r.request_focus();
            }
            self.note_focused = r.has_focus();
            return;
        }
        let text = if self.store.note.is_empty() {
            crate::i18n::tr("A note. Click to write.")
        } else {
            &self.store.note
        };
        let g = ui::para(
            &p,
            text,
            theme::sans(11.5),
            if self.store.note.is_empty() {
                pal.dim
            } else {
                pal.text
            },
            inner.width(),
            3,
        );
        p.galley(inner.min, g, pal.text);
        if ui::hit(ui, t, "note").clicked() {
            self.note_editing = true;
            self.note_focused = false;
        }
    }

    fn countdown_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let s = &self.store.settings;
        let target = parse_date(&s.countdown_date);
        let Some((y, m, d)) = target else {
            p.text(
                t.min + Vec2::new(12.0, 14.0),
                Align2::LEFT_CENTER,
                "Countdown",
                theme::semibold(11.0),
                pal.text,
            );
            let g = ui::para(
                p,
                crate::i18n::tr("Set what and when in Settings → Widgets."),
                theme::sans(11.0),
                pal.dim,
                t.width() - 24.0,
                2,
            );
            p.galley(t.min + Vec2::new(12.0, 28.0), g, pal.dim);
            return;
        };
        let now = sys::local_time();
        let left = days_from_civil(y, m, d)
            - days_from_civil(now.wYear as i32, now.wMonth as u32, now.wDay as u32);
        let (num, unit) = match left {
            0 => (crate::i18n::tr("Today").to_string(), ""),
            1 => ("1".into(), crate::i18n::tr("day to go")),
            n if n > 0 => (n.to_string(), crate::i18n::tr("days to go")),
            n => ((-n).to_string(), crate::i18n::tr("days since")),
        };
        p.text(
            t.min + Vec2::new(12.0, 30.0),
            Align2::LEFT_CENTER,
            &num,
            theme::bold(28.0),
            pal.icon_on,
        );
        let nw = ui::text_width(p, &num, theme::bold(28.0));
        p.text(
            t.min + Vec2::new(18.0 + nw, 34.0),
            Align2::LEFT_CENTER,
            unit,
            theme::medium(11.0),
            pal.dim,
        );
        let label = if s.countdown_label.is_empty() {
            s.countdown_date.clone()
        } else {
            s.countdown_label.clone()
        };
        ui::text(
            p,
            t.min + Vec2::new(12.0, 56.0),
            Align2::LEFT_CENTER,
            &label,
            theme::semibold(11.5),
            pal.accent,
            t.width() - 24.0,
        );
    }

    fn sun_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let now = sys::local_time();
        let days = days_from_civil(now.wYear as i32, now.wMonth as u32, now.wDay as u32) as f64
            + (now.wHour as f64 + now.wMinute as f64 / 60.0) / 24.0
            - utc_offset_minutes() as f64 / 1440.0;
        let age = moon_age(days);
        // The moon, one strip per pixel row: the lit part runs from the shadow's
        // edge (an ellipse) to the rim, on the right while waxing, the left after.
        let c = Pos2::new(t.right() - 30.0, t.center().y);
        let r = 16.0f32;
        p.circle_filled(c, r, mix(pal.tile, Color32::BLACK, 0.35));
        let edge = (age * std::f64::consts::TAU).cos() as f32;
        for row in 0..(2.0 * r) as i32 {
            let y = row as f32 + 0.5 - r;
            let w = (r * r - y * y).max(0.0).sqrt();
            let (a, b) = if age < 0.5 {
                (w * edge, w)
            } else {
                (-w, -w * edge)
            };
            if b > a {
                p.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(c.x + a, c.y + y - 0.5),
                        Pos2::new(c.x + b, c.y + y + 0.5),
                    ),
                    0.0,
                    Color32::from_rgb(236, 232, 214),
                );
            }
        }
        let Some(place) = &self.store.settings.weather_place else {
            p.text(
                t.min + Vec2::new(12.0, 20.0),
                Align2::LEFT_CENTER,
                moon_name(age),
                theme::semibold(11.5),
                pal.text,
            );
            let g = ui::para(
                p,
                crate::i18n::tr("Set a weather place for sunrise and sunset."),
                theme::sans(10.5),
                pal.dim,
                t.width() - 70.0,
                2,
            );
            p.galley(t.min + Vec2::new(12.0, 32.0), g, pal.dim);
            return;
        };
        let off = utc_offset_minutes() as f64 / 60.0;
        match sun_times(
            place.lat,
            place.lon,
            now.wYear as i32,
            now.wMonth as u32,
            now.wDay as u32,
            off,
        ) {
            Some((rise, set)) => {
                icons::at(
                    p,
                    Icon::Sun,
                    t.min + Vec2::new(18.0, 16.0),
                    11.0,
                    theme::kind::ORANGE,
                );
                p.text(
                    t.min + Vec2::new(30.0, 16.0),
                    Align2::LEFT_CENTER,
                    format!("{}  →  {}", hm(rise), hm(set)),
                    theme::semibold(11.5),
                    pal.text,
                );
                let day = (set - rise).rem_euclid(24.0);
                p.text(
                    t.min + Vec2::new(12.0, 35.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::trf(
                        "{}h {}m of daylight",
                        &[
                            &(day as u32),
                            &(format!("{:02}", ((day.fract()) * 60.0) as u32)),
                        ],
                    ),
                    theme::sans(10.5),
                    pal.dim,
                );
            }
            None => {
                p.text(
                    t.min + Vec2::new(12.0, 20.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr("The sun doesn't set or rise today"),
                    theme::sans(10.5),
                    pal.dim,
                );
            }
        }
        p.text(
            t.min + Vec2::new(12.0, 56.0),
            Align2::LEFT_CENTER,
            moon_name(age),
            theme::medium(11.0),
            pal.text,
        );
    }

    fn plain_weather(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let (current, days, error) = {
            let w = self.weather.lock().unwrap();
            (w.current.clone(), w.days.clone(), w.error.clone())
        };
        let say = |text: &str| {
            ui::text(
                p,
                t.min + Vec2::new(12.0, t.height() / 2.0),
                Align2::LEFT_CENTER,
                text,
                theme::sans(10.5),
                pal.dim,
                t.width() - 24.0,
            );
        };
        let Some(place) = &self.store.settings.weather_place else {
            return say(crate::i18n::tr(
                "Pick a weather place in Settings → Widgets",
            ));
        };
        let Some(c) = current else {
            return say(&error.unwrap_or_else(|| crate::i18n::tr("Getting the weather…").into()));
        };
        let (sky, _) = crate::weather::describe(c.code, c.is_day);
        let sky = crate::i18n::tr(sky);
        p.text(
            t.min + Vec2::new(12.0, 27.0),
            Align2::LEFT_CENTER,
            format!("{:.0}°", c.temp),
            theme::bold(28.0),
            pal.icon_on,
        );
        ui::text(
            p,
            Pos2::new(t.left() + 70.0, t.top() + 21.0),
            Align2::LEFT_CENTER,
            sky,
            theme::semibold(12.0),
            pal.text,
            t.width() - 82.0,
        );
        ui::text(
            p,
            Pos2::new(t.left() + 70.0, t.top() + 36.0),
            Align2::LEFT_CENTER,
            &place.name,
            theme::sans(10.0),
            pal.dim,
            t.width() - 82.0,
        );
        if let Some(d) = days.first() {
            p.text(
                Pos2::new(t.left() + 12.0, t.bottom() - 13.0),
                Align2::LEFT_CENTER,
                crate::i18n::trf(
                    "Today {}° to {}°",
                    &[&(format!("{:.0}", d.min)), &(format!("{:.0}", d.max))],
                ),
                theme::sans(10.5),
                pal.dim,
            );
        }
    }

    /// The meeting clock: minutes left in a calendar event going on right now.
    pub(crate) fn meeting_left(&self, ctx: &egui::Context) -> Option<u32> {
        let url = self.store.settings.calendar_url.trim().to_string();
        if url.is_empty() || !self.store.settings.meeting_clock {
            return None;
        }
        let events = crate::probe::with(4, ctx, |pr| {
            pr.calendar = url.clone();
            pr.events.clone().filter(|e| e.0 == url).map(|e| e.1)
        })?
        .ok()?;
        let now = sys::local_time();
        let now = (
            now.wYear as i32,
            now.wMonth as u32,
            now.wDay as u32,
            now.wHour as u32 * 60 + now.wMinute as u32,
        );
        events.iter().filter_map(|e| e.minutes_left(now)).min()
    }

    /// What's left of today on the calendar, as (time, title), all-day ones first.
    fn todays_events(&self, ctx: &egui::Context) -> Vec<(String, String)> {
        let url = self.store.settings.calendar_url.trim().to_string();
        if url.is_empty() {
            return Vec::new();
        }
        let Some(Ok(events)) = crate::probe::with(4, ctx, |pr| {
            pr.calendar = url.clone();
            pr.events.clone().filter(|e| e.0 == url).map(|e| e.1)
        }) else {
            return Vec::new();
        };
        upcoming(&events)
    }

    fn agenda_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let url = self.store.settings.calendar_url.trim().to_string();
        let events = crate::probe::with(4, ui.ctx(), |pr| {
            pr.calendar = url.clone();
            pr.events.clone().filter(|e| e.0 == url).map(|e| e.1)
        });
        p.text(
            t.min + Vec2::new(12.0, 13.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Up next"),
            theme::semibold(11.0),
            pal.dim,
        );
        let say = |text: &str| {
            ui::text(
                p,
                t.min + Vec2::new(12.0, 44.0),
                Align2::LEFT_CENTER,
                text,
                theme::sans(10.5),
                pal.dim,
                t.width() - 24.0,
            );
        };
        let events = match (url.is_empty(), events) {
            (true, _) => {
                return say(crate::i18n::tr(
                    "Add a calendar address in Settings → Widgets",
                ));
            }
            (_, None) => return say(crate::i18n::tr("Reading your calendar…")),
            (_, Some(Err(e))) => return say(&e),
            (_, Some(Ok(e))) => e,
        };
        let left = upcoming(&events);
        if left.is_empty() {
            return say(crate::i18n::tr("Nothing else today"));
        }
        for (i, (when, title)) in left.iter().take(3).enumerate() {
            let y = t.top() + 30.0 + i as f32 * 15.0;
            p.text(
                Pos2::new(t.left() + 12.0, y),
                Align2::LEFT_CENTER,
                when,
                theme::semibold(10.0),
                if i == 0 { pal.accent } else { pal.text },
            );
            ui::text(
                p,
                Pos2::new(t.left() + 62.0, y),
                Align2::LEFT_CENTER,
                title,
                theme::sans(10.5),
                pal.text,
                t.width() - 74.0,
            );
        }
        ui.ctx().request_repaint_after(Duration::from_secs(30));
    }

    fn prices_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let symbols = crate::probe::parse_symbols(&self.store.settings.tickers);
        let prices = crate::probe::with(5, ui.ctx(), |pr| {
            pr.symbols = symbols.clone();
            pr.prices.clone().filter(|x| x.0 == symbols).map(|x| x.1)
        });
        let say = |text: &str| {
            p.text(
                t.min + Vec2::new(12.0, 13.0),
                Align2::LEFT_CENTER,
                "Prices",
                theme::semibold(11.0),
                pal.dim,
            );
            ui::text(
                p,
                t.min + Vec2::new(12.0, 44.0),
                Align2::LEFT_CENTER,
                text,
                theme::sans(10.5),
                pal.dim,
                t.width() - 24.0,
            );
        };
        let rows = match (symbols.is_empty(), prices) {
            (true, _) => return say(crate::i18n::tr("Add symbols in Settings → Widgets")),
            (_, None) => return say(crate::i18n::tr("Fetching…")),
            (_, Some(Err(e))) => return say(&e),
            (_, Some(Ok(rows))) => rows,
        };
        let n = rows.len() as f32;
        for (i, x) in rows.iter().enumerate() {
            let y = t.top() + t.height() * (i as f32 + 0.5) / n;
            let up = x.change >= 0.0;
            let color = if up {
                theme::kind::GREEN
            } else {
                theme::kind::RED
            };
            p.text(
                Pos2::new(t.left() + 12.0, y),
                Align2::LEFT_CENTER,
                &x.symbol,
                theme::semibold(11.0),
                pal.text,
            );
            let digits = if x.price >= 1000.0 {
                0
            } else if x.price >= 1.0 {
                2
            } else {
                4
            };
            p.text(
                Pos2::new(t.right() - 60.0, y),
                Align2::RIGHT_CENTER,
                number((x.price * 10f64.powi(digits)).round() / 10f64.powi(digits)),
                theme::medium(11.0),
                pal.icon_on,
            );
            p.text(
                Pos2::new(t.right() - 12.0, y),
                Align2::RIGHT_CENTER,
                format!("{}{:.1}%", if up { "+" } else { "−" }, x.change.abs()),
                theme::semibold(10.5),
                color,
            );
        }
    }

    fn currency_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter();
        let pairs = crate::probe::parse_pairs(&self.store.settings.currencies);
        let key = pairs.join(",");
        let rates = crate::probe::with(3, ui.ctx(), |pr| {
            pr.pairs = pairs.clone();
            pr.rates.clone().filter(|r| r.0 == key).map(|r| r.1)
        });
        p.text(
            t.min + Vec2::new(12.0, 13.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Rates"),
            theme::semibold(11.0),
            pal.dim,
        );
        let rows: Vec<(String, f64)> = match (&pairs.is_empty(), rates) {
            (true, _) => {
                ui::text(
                    p,
                    t.min + Vec2::new(12.0, 44.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr("Pick currencies in Settings → Widgets"),
                    theme::sans(10.5),
                    pal.dim,
                    t.width() - 24.0,
                );
                return;
            }
            (_, None) => {
                p.text(
                    t.min + Vec2::new(12.0, 44.0),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr("Fetching…"),
                    theme::sans(10.5),
                    pal.dim,
                );
                return;
            }
            (_, Some(Err(e))) => {
                ui::text(
                    p,
                    t.min + Vec2::new(12.0, 44.0),
                    Align2::LEFT_CENTER,
                    &e,
                    theme::sans(10.5),
                    pal.dim,
                    t.width() - 24.0,
                );
                return;
            }
            (_, Some(Ok(rows))) => rows,
        };
        let n = rows.len() as f32;
        for (i, (pair, rate)) in rows.iter().enumerate() {
            let y = t.top() + 22.0 + (t.height() - 30.0) * (i as f32 + 0.5) / n;
            let size = if n == 1.0 { 20.0 } else { 12.0 };
            p.text(
                Pos2::new(t.left() + 12.0, y),
                Align2::LEFT_CENTER,
                pair,
                theme::medium(10.5),
                pal.dim,
            );
            let digits = if *rate >= 100.0 {
                0
            } else if *rate >= 1.0 {
                3
            } else {
                5
            };
            p.text(
                Pos2::new(t.right() - 12.0, y),
                Align2::RIGHT_CENTER,
                number((rate * 10f64.powi(digits)).round() / 10f64.powi(digits)),
                theme::semibold(size),
                pal.icon_on,
            );
        }
    }

    fn record_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let m = self.media.lock().unwrap().clone();
        // 33⅓ turns a minute while playing; it stops where it is on pause.
        if m.playing && !self.reduced() {
            self.record_turn +=
                ui.input(|i| i.stable_dt).min(0.1) * 33.3 / 60.0 * std::f32::consts::TAU;
            self.next_frame(ui.ctx());
        }
        let c = t.left_center() + Vec2::new(8.0 + 28.0, 0.0);
        let r = 28.0;
        p.circle_filled(c, r, Color32::from_rgb(18, 18, 20));
        for g in [24.5, 22.0, 19.5, 17.0] {
            p.circle_stroke(c, g, Stroke::new(0.6, Color32::from_white_alpha(18)));
        }
        // A sheen that stays put while the record turns under it.
        p.circle_stroke(c, r - 1.5, Stroke::new(1.0, Color32::from_white_alpha(26)));
        match &self.art {
            Some(tex) => turned_disc(&p, tex.id(), c, 13.5, self.record_turn),
            None => {
                p.circle_filled(c, 13.5, pal.accent);
            }
        }
        p.circle_filled(c, 2.0, Color32::from_rgb(18, 18, 20));
        let x = c.x + r + 10.0;
        let w = t.right() - 10.0 - x;
        let (title, artist) = if m.available {
            (m.title.as_str(), m.artist.as_str())
        } else {
            ("Nothing playing", "")
        };
        ui::text(
            &p,
            Pos2::new(x, t.center().y - 8.0),
            Align2::LEFT_CENTER,
            title,
            theme::semibold(11.5),
            pal.text,
            w,
        );
        ui::text(
            &p,
            Pos2::new(x, t.center().y + 8.0),
            Align2::LEFT_CENTER,
            artist,
            theme::sans(10.5),
            pal.dim,
            w,
        );
    }

    fn cover_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let m = self.media.lock().unwrap().clone();
        if !m.available {
            icons::at(
                &p,
                Icon::Music,
                t.center() - Vec2::new(0.0, 8.0),
                16.0,
                pal.dim,
            );
            p.text(
                t.center() + Vec2::new(0.0, 14.0),
                Align2::CENTER_CENTER,
                "Nothing playing",
                theme::sans(10.5),
                pal.dim,
            );
            return;
        }
        let art = Rect::from_min_size(t.min + Vec2::new(8.0, 8.0), Vec2::splat(55.0));
        match &self.art {
            Some(tex) => ui::image_fill(ui, tex, art, 8.0, Color32::WHITE),
            None => {
                p.rect_filled(art, 8.0, pal.chip);
                icons::at(&p, Icon::Music, art.center(), 16.0, pal.dim);
            }
        }
        let x = art.right() + 8.0;
        let w = t.right() - 10.0 - x;
        ui::text(
            &p,
            Pos2::new(x, t.top() + 16.0),
            Align2::LEFT_CENTER,
            &m.title,
            theme::semibold(11.5),
            pal.text,
            w,
        );
        ui::text(
            &p,
            Pos2::new(x, t.top() + 30.0),
            Align2::LEFT_CENTER,
            &m.artist,
            theme::sans(10.5),
            pal.dim,
            w,
        );
        let frac = if m.duration > 0.0 {
            (m.position_now() / m.duration) as f32
        } else {
            0.0
        };
        let line = Rect::from_min_size(Pos2::new(x, t.top() + 41.0), Vec2::new(w, 2.0));
        p.rect_filled(line, 1.0, pal.chip);
        p.rect_filled(
            Rect::from_min_size(line.min, Vec2::new(w * frac.clamp(0.0, 1.0), 2.0)),
            1.0,
            pal.accent,
        );
        let y = t.top() + 56.0;
        for (i, (icon, cmd)) in [
            (Icon::Prev, MediaCmd::Prev),
            (
                if m.playing { Icon::Pause } else { Icon::Play },
                MediaCmd::Toggle,
            ),
            (Icon::Next, MediaCmd::Next),
        ]
        .into_iter()
        .enumerate()
        {
            if ui::icon_button(
                ui,
                Pos2::new(x + 10.0 + i as f32 * 26.0, y),
                22.0,
                icon,
                11.0,
                pal.text,
                None,
                pal.tile_hover,
            )
            .clicked()
            {
                let _ = self.media_tx.send(cmd);
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    fn photo_tile(&mut self, ui: &mut Ui, t: Rect, pal: &Palette) {
        let p = ui.painter().clone();
        let Some(path) = self.photos.next(&self.store.settings.photos_folder.clone()) else {
            icons::at(
                &p,
                Icon::Image,
                t.center() - Vec2::new(0.0, 8.0),
                16.0,
                pal.dim,
            );
            p.text(
                t.center() + Vec2::new(0.0, 14.0),
                Align2::CENTER_CENTER,
                crate::i18n::tr("No pictures found yet"),
                theme::sans(10.5),
                pal.dim,
            );
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            return;
        };
        let key = format!("photo:{}", path.display());
        let ctx = ui.ctx().clone();
        if let Some(tex) = self
            .images
            .get(&ctx, &key, || Source::File(path.clone(), 480))
        {
            ui::image_fill(ui, &tex, t, 12.0, Color32::WHITE);
        } else {
            p.rect_filled(t, 12.0, pal.chip);
        }
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }
}

fn clock(ui: &Ui, t: Rect, pal: &Palette, cities: &[String]) {
    let p = ui.painter();
    let now = sys::local_time();
    const DAYS: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let day = crate::i18n::tr(
        DAYS[weekday(now.wYear as i32, now.wMonth as u32, now.wDay as u32) as usize],
    );
    let found: Vec<(&str, String, i64)> = cities
        .iter()
        .filter_map(|c| CITIES.iter().find(|x| x.0 == c.as_str()))
        .filter_map(|(name, key)| {
            sys::time_in_zone(key)
                .map(|(there, off)| (*name, sys::clock_text(there.wHour, there.wMinute), off))
        })
        .collect();
    match found.as_slice() {
        [] => {
            p.text(
                t.min + Vec2::new(12.0, 28.0),
                Align2::LEFT_CENTER,
                sys::clock_text(now.wHour, now.wMinute),
                theme::bold(28.0),
                pal.icon_on,
            );
            p.text(
                t.min + Vec2::new(12.0, 56.0),
                Align2::LEFT_CENTER,
                format!("{day}, {}", now.wDay),
                theme::medium(11.0),
                pal.dim,
            );
        }
        [(name, time, off)] => {
            p.text(
                t.min + Vec2::new(12.0, 24.0),
                Align2::LEFT_CENTER,
                sys::clock_text(now.wHour, now.wMinute),
                theme::bold(24.0),
                pal.icon_on,
            );
            p.text(
                t.min + Vec2::new(12.0, 47.0),
                Align2::LEFT_CENTER,
                format!("{day}, {}", now.wDay),
                theme::medium(10.5),
                pal.dim,
            );
            ui::text(
                p,
                t.min + Vec2::new(12.0, 61.0),
                Align2::LEFT_CENTER,
                &format!("{name} {time} · {}", offset_text(*off)),
                theme::medium(10.5),
                pal.accent,
                t.width() - 24.0,
            );
        }
        many => {
            p.text(
                t.min + Vec2::new(12.0, 26.0),
                Align2::LEFT_CENTER,
                sys::clock_text(now.wHour, now.wMinute),
                theme::bold(20.0),
                pal.icon_on,
            );
            p.text(
                t.min + Vec2::new(12.0, 47.0),
                Align2::LEFT_CENTER,
                &day[..3],
                theme::medium(10.5),
                pal.dim,
            );
            let x = t.left() + 78.0;
            let rows = many.len() as f32;
            for (i, (name, time, off)) in many.iter().enumerate() {
                let y = t.center().y + (i as f32 - (rows - 1.0) / 2.0) * 17.0;
                ui::text(
                    p,
                    Pos2::new(x, y - 4.0),
                    Align2::LEFT_CENTER,
                    name,
                    theme::medium(10.0),
                    pal.dim,
                    52.0,
                );
                p.text(
                    Pos2::new(t.right() - 10.0, y - 4.0),
                    Align2::RIGHT_CENTER,
                    time,
                    theme::semibold(10.5),
                    pal.text,
                );
                p.text(
                    Pos2::new(x, y + 6.0),
                    Align2::LEFT_CENTER,
                    offset_text(*off),
                    theme::sans(8.5),
                    pal.faint,
                );
            }
        }
    }
    ui.ctx().request_repaint_after(Duration::from_secs(5));
}

fn analog(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let now = sys::local_time();
    let c = Pos2::new(t.left() + 40.0, t.center().y);
    let r = 28.0;
    p.circle_filled(c, r, mix(pal.tile, pal.chip, 0.6));
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let d = Vec2::angled(a);
        p.line_segment(
            [c + d * (r - 5.0), c + d * (r - 2.0)],
            Stroke::new(if i % 3 == 0 { 2.0 } else { 1.0 }, pal.dim),
        );
    }
    let mins = now.wMinute as f32 + now.wSecond as f32 / 60.0;
    let hours = (now.wHour % 12) as f32 + mins / 60.0;
    let hand = |frac: f32, len: f32, w: f32, col: Color32| {
        let a = frac * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        p.line_segment([c, c + Vec2::angled(a) * len], Stroke::new(w, col));
    };
    hand(hours / 12.0, r * 0.5, 2.5, pal.icon_on);
    hand(mins / 60.0, r * 0.78, 1.8, pal.icon_on);
    hand(now.wSecond as f32 / 60.0, r * 0.82, 1.0, pal.accent);
    p.circle_filled(c, 2.5, pal.accent);
    const DAYS: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    let day = crate::i18n::tr(
        DAYS[weekday(now.wYear as i32, now.wMonth as u32, now.wDay as u32) as usize],
    );
    p.text(
        Pos2::new(t.left() + 82.0, t.center().y - 8.0),
        Align2::LEFT_CENTER,
        day,
        theme::semibold(11.0),
        pal.accent,
    );
    p.text(
        Pos2::new(t.left() + 82.0, t.center().y + 8.0),
        Align2::LEFT_CENTER,
        sys::clock_text(now.wHour, now.wMinute),
        theme::medium(12.0),
        pal.text,
    );
    ui.ctx().request_repaint_after(Duration::from_millis(1000));
}

fn progress(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let now = sys::local_time();
    let (y, m, d) = (now.wYear as i32, now.wMonth as u32, now.wDay as u32);
    let day_frac = (now.wHour as f64 * 60.0 + now.wMinute as f64) / 1440.0;
    let today = days_from_civil(y, m, d) as f64 + day_frac;
    let span = |a: i64, b: i64| ((today - a as f64) / (b - a) as f64).clamp(0.0, 1.0);
    let week_start = days_from_civil(y, m, d) - weekday(y, m, d);
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let rows = [
        (crate::i18n::tr("Day"), day_frac),
        (crate::i18n::tr("Week"), span(week_start, week_start + 7)),
        (
            crate::i18n::tr("Month"),
            span(days_from_civil(y, m, 1), days_from_civil(ny, nm, 1)),
        ),
        (
            crate::i18n::tr("Year"),
            span(days_from_civil(y, 1, 1), days_from_civil(y + 1, 1, 1)),
        ),
    ];
    for (i, (name, f)) in rows.into_iter().enumerate() {
        let cy = t.top() + 13.0 + i as f32 * 15.0;
        p.text(
            Pos2::new(t.left() + 12.0, cy),
            Align2::LEFT_CENTER,
            name,
            theme::medium(10.0),
            pal.dim,
        );
        let bar = Rect::from_min_size(
            Pos2::new(t.left() + 52.0, cy - 2.0),
            Vec2::new(t.width() - 96.0, 4.0),
        );
        p.rect_filled(bar, 2.0, pal.chip);
        p.rect_filled(
            Rect::from_min_size(bar.min, Vec2::new(bar.width() * f as f32, 4.0)),
            2.0,
            pal.accent,
        );
        p.text(
            Pos2::new(t.right() - 12.0, cy),
            Align2::RIGHT_CENTER,
            format!("{:.0}%", f * 100.0),
            theme::mono(10.0),
            pal.text,
        );
    }
}

fn battery(ui: &Ui, t: Rect, pal: &Palette) {
    let p = ui.painter();
    let b = hw::battery();
    p.text(
        t.min + Vec2::new(12.0, 14.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr("This PC"),
        theme::semibold(11.0),
        pal.text,
    );
    if !b.present {
        let g = ui::para(
            p,
            crate::i18n::tr("No battery: this PC runs on mains power."),
            theme::sans(10.5),
            pal.dim,
            t.width() - 24.0,
            2,
        );
        p.galley(t.min + Vec2::new(12.0, 28.0), g, pal.dim);
        return;
    }
    let col = if b.charging {
        theme::kind::GREEN
    } else if b.percent <= 15 {
        theme::kind::RED
    } else {
        pal.accent
    };
    p.text(
        t.min + Vec2::new(12.0, 38.0),
        Align2::LEFT_CENTER,
        format!("{}%", b.percent),
        theme::bold(24.0),
        pal.icon_on,
    );
    p.text(
        Pos2::new(t.right() - 12.0, t.top() + 14.0),
        Align2::RIGHT_CENTER,
        match b.secs_left {
            _ if b.charging => crate::i18n::tr("Charging").to_string(),
            Some(s) if s >= 3600 => crate::i18n::trf(
                "{}h {}m left",
                &[&(s / 3600), &(format!("{:02}", s / 60 % 60))],
            ),
            Some(s) => crate::i18n::trf("{} min left", &[&((s / 60).max(1))]),
            None => "On battery".to_string(),
        },
        theme::medium(10.5),
        fade(col, 0.9),
    );
    let bar = Rect::from_min_size(
        t.min + Vec2::new(12.0, 56.0),
        Vec2::new(t.width() - 24.0, 5.0),
    );
    p.rect_filled(bar, 2.5, pal.chip);
    p.rect_filled(
        Rect::from_min_size(
            bar.min,
            Vec2::new(bar.width() * b.percent as f32 / 100.0, 5.0),
        ),
        2.5,
        col,
    );
}

/// "2026-12-25" as (year, month, day).
pub fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let mut it = s.trim().split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    (it.next().is_none() && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_and_moon_are_sane() {
        // London, 21 June 2026: sunrise about 03:43 UTC, sunset about 20:21 UTC.
        let (rise, set) = sun_times(51.5, -0.13, 2026, 6, 21, 0.0).unwrap();
        assert!(
            (rise - 3.72).abs() < 0.1 && (set - 20.35).abs() < 0.1,
            "{rise} {set}"
        );
        assert!(sun_times(78.0, 15.0, 2026, 6, 21, 0.0).is_none()); // Svalbard: midnight sun
        // 2026-01-03 was a full moon.
        let age = moon_age(days_from_civil(2026, 1, 3) as f64 + 0.5);
        assert!((age - 0.5).abs() < 0.04, "{age}");
        assert_eq!(parse_date("2026-12-25"), Some((2026, 12, 25)));
        assert_eq!(parse_date("2026-13-01"), None);
    }
}
