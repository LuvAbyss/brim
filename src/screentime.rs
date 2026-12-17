//! Screen time for the widget: how long this PC has been in use today, and in
//! which apps. Counted every 10 seconds while someone has touched the mouse or
//! keyboard in the last two minutes; kept in %APPDATA%\Brim\screentime.json so a
//! restart doesn't lose the day. Nothing leaves the PC.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Day {
    /// "2026-12-06".
    pub date: String,
    pub secs: u64,
    /// Seconds per app ("Code", "Chrome"), most used first.
    pub apps: Vec<(String, u64)>,
    /// Seconds per game: apps that ran full screen (Windows' own game state).
    #[serde(default)]
    pub games: Vec<(String, u64)>,
}

static TODAY: Mutex<Option<Day>> = Mutex::new(None);
const STEP: u64 = 10;

/// Today so far, starting the counter the first time.
pub fn today() -> Day {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(run);
    });
    TODAY.lock().unwrap().clone().unwrap_or_default()
}

fn file() -> std::path::PathBuf {
    crate::store::data_dir().join("screentime.json")
}

fn date_now() -> String {
    let t = crate::sys::local_time();
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

fn run() {
    let mut day: Day = std::fs::read(file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut ticks = 0u32;
    loop {
        std::thread::sleep(Duration::from_secs(STEP));
        let date = date_now();
        if day.date != date {
            day = Day {
                date,
                ..Default::default()
            };
        }
        if crate::sys::idle_secs() < 120 {
            let app = crate::sys::foreground_app().unwrap_or_else(|| "Other".into());
            if crate::sys::game_running() {
                bump(&mut day.games, &app, STEP);
            }
            add(&mut day, app, STEP);
        }
        *TODAY.lock().unwrap() = Some(day.clone());
        ticks += 1;
        if ticks.is_multiple_of(6) {
            let _ = std::fs::write(file(), serde_json::to_vec(&day).unwrap_or_default());
        }
    }
}

fn add(day: &mut Day, app: String, secs: u64) {
    day.secs += secs;
    bump(&mut day.apps, &app, secs);
}

/// Add time to one app, keeping the list most-used first.
fn bump(list: &mut Vec<(String, u64)>, app: &str, secs: u64) {
    match list.iter_mut().find(|a| a.0 == app) {
        Some(a) => a.1 += secs,
        None => list.push((app.to_string(), secs)),
    }
    list.sort_by(|a, b| b.1.cmp(&a.1));
}

/// "3 h 05 min", "42 min", "under a minute".
pub fn span(secs: u64) -> String {
    let m = secs / 60;
    match m {
        0 => "under a minute".into(),
        1..=59 => crate::i18n::trf("{} min", &[&(m)]),
        _ => crate::i18n::trf("{} h {} min", &[&(m / 60), &(format!("{:02}", m % 60))]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_sorts() {
        let mut d = Day::default();
        add(&mut d, "Code".into(), 10);
        add(&mut d, "Chrome".into(), 10);
        add(&mut d, "Chrome".into(), 10);
        assert_eq!(d.secs, 30);
        assert_eq!(d.apps[0], ("Chrome".to_string(), 20));
        assert_eq!(span(30), "under a minute");
        assert_eq!(span(42 * 60), "42 min");
        assert_eq!(span(185 * 60), "3 h 05 min");
    }
}
