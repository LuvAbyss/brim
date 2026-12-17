//! Weather from Open-Meteo (free, no API key). Places are found with its
//! geocoding search, or from Windows location when the person asks for it.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::Value;

use crate::store::Place;

/// One day of the forecast (the Widgets tile shows today's high and low).
#[derive(Clone, Default)]
#[allow(dead_code)]
pub struct Day {
    pub code: i64,
    pub max: f64,
    pub min: f64,
    /// "2026-12-05"
    pub date: String,
}

#[derive(Clone, Default)]
pub struct Current {
    pub temp: f64,
    pub code: i64,
    pub is_day: bool,
    pub humidity: f64,
    pub wind: f64,
}

#[derive(Default)]
pub struct WeatherState {
    pub current: Option<Current>,
    pub days: Vec<Day>,
    pub search_results: Vec<Place>,
    /// A place found from Windows location, for the UI to save.
    pub located: Option<Place>,
    pub busy: bool,
    pub error: Option<String>,
}

pub enum WeatherCmd {
    Refresh(Place, bool),
    Search(String),
    Locate,
}

pub fn spawn(state: Arc<Mutex<WeatherState>>, rx: Receiver<WeatherCmd>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut last: Option<(Place, bool, Instant)> = None;
        loop {
            let cmd = match rx.recv_timeout(Duration::from_secs(60)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // Refresh on request, and on its own every 15 minutes.
            let cmd = cmd.or_else(|| match &last {
                Some((p, f, at)) if at.elapsed() > Duration::from_secs(15 * 60) => {
                    Some(WeatherCmd::Refresh(p.clone(), *f))
                }
                _ => None,
            });
            let Some(cmd) = cmd else { continue };
            state.lock().unwrap().busy = true;
            ctx.request_repaint();
            let result = match cmd {
                WeatherCmd::Refresh(place, f) => {
                    let r = forecast(&place, f);
                    last = Some((place, f, Instant::now()));
                    r.map(|(c, d)| {
                        let mut s = state.lock().unwrap();
                        s.current = Some(c);
                        s.days = d;
                    })
                }
                WeatherCmd::Search(q) => {
                    search(&q).map(|r| state.lock().unwrap().search_results = r)
                }
                WeatherCmd::Locate => locate().map(|p| state.lock().unwrap().located = Some(p)),
            };
            let mut s = state.lock().unwrap();
            s.busy = false;
            s.error = result.err();
            drop(s);
            ctx.request_repaint();
        }
    });
}

fn get_json(url: &str) -> Result<Value, String> {
    ureq::get(url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json::<Value>()
        .map_err(|e| e.to_string())
}

fn forecast(p: &Place, fahrenheit: bool) -> Result<(Current, Vec<Day>), String> {
    let unit = if fahrenheit { "fahrenheit" } else { "celsius" };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}\
         &current=temperature_2m,weather_code,is_day,relative_humidity_2m,wind_speed_10m\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=5&timezone=auto&temperature_unit={unit}",
        p.lat, p.lon
    );
    let v = get_json(&url)?;
    let c = &v["current"];
    let current = Current {
        temp: c["temperature_2m"].as_f64().unwrap_or_default(),
        code: c["weather_code"].as_i64().unwrap_or_default(),
        is_day: c["is_day"].as_i64() == Some(1),
        humidity: c["relative_humidity_2m"].as_f64().unwrap_or_default(),
        wind: c["wind_speed_10m"].as_f64().unwrap_or_default(),
    };
    let d = &v["daily"];
    let n = d["time"].as_array().map_or(0, Vec::len);
    let days = (0..n)
        .map(|i| Day {
            code: d["weather_code"][i].as_i64().unwrap_or_default(),
            max: d["temperature_2m_max"][i].as_f64().unwrap_or_default(),
            min: d["temperature_2m_min"][i].as_f64().unwrap_or_default(),
            date: d["time"][i].as_str().unwrap_or_default().to_string(),
        })
        .collect();
    Ok((current, days))
}

fn search(q: &str) -> Result<Vec<Place>, String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=6&name={}",
        encode(q)
    );
    let v = get_json(&url)?;
    Ok(v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    let parts: Vec<&str> = ["name", "admin1", "country"]
                        .iter()
                        .filter_map(|k| r[*k].as_str())
                        .collect();
                    Place {
                        name: parts.join(", "),
                        lat: r["latitude"].as_f64().unwrap_or_default(),
                        lon: r["longitude"].as_f64().unwrap_or_default(),
                    }
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Ask Windows where this PC is. Only called when the person presses "Use my location".
fn locate() -> Result<Place, String> {
    use windows::Devices::Geolocation::Geolocator;
    let pos = Geolocator::new()
        .and_then(|g| g.GetGeopositionAsync())
        .and_then(|op| op.join())
        .and_then(|p| p.Coordinate())
        .and_then(|c| c.Point())
        .and_then(|p| p.Position())
        .map_err(|e| crate::i18n::trf("Location unavailable: {}", &[&(e.message())]))?;
    Ok(Place {
        name: "📍".into(),
        lat: pos.Latitude,
        lon: pos.Longitude,
    })
}

pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A WMO weather code as (description key, icon).
pub fn describe(code: i64, is_day: bool) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear sky", if is_day { "☀" } else { "🌙" }),
        1 | 2 => ("Partly cloudy", if is_day { "⛅" } else { "☁" }),
        3 => ("Cloudy", "☁"),
        45 | 48 => ("Fog", "🌫"),
        51..=57 => ("Drizzle", "🌦"),
        61..=67 => ("Rain", "🌧"),
        71..=77 | 85 | 86 => ("Snow", "❄"),
        80..=82 => ("Showers", "🌦"),
        95..=99 => ("Thunderstorm", "⛈"),
        _ => ("Cloudy", "☁"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("Hà Nội"), "H%C3%A0%20N%E1%BB%99i");
    }

    #[test]
    fn describes_codes() {
        assert_eq!(describe(0, true).0, "Clear sky");
        assert_eq!(describe(95, true).0, "Thunderstorm");
    }
}
