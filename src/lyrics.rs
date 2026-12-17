//! Lyrics from LRCLIB (lrclib.net), looked up once per song: timed lines when
//! there are any, plain text otherwise.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use serde_json::Value;

/// How far ahead of the music a line lights up, so it's there as it's sung.
const LEAD: f64 = 0.25;

#[derive(Default)]
pub struct Lyrics {
    /// "artist\ntitle" of the song these lines belong to.
    pub key: String,
    /// (seconds, text); seconds is -1 for unsynced lines. "♪" marks a gap.
    pub lines: Vec<(f64, String)>,
    pub busy: bool,
}

impl Lyrics {
    pub fn synced(&self) -> bool {
        self.lines.first().is_some_and(|l| l.0 >= 0.0)
    }

    /// The line being sung at `pos` seconds.
    pub fn current(&self, pos: f64) -> Option<usize> {
        if !self.synced() {
            return None;
        }
        self.lines.iter().rposition(|l| l.0 <= pos + LEAD)
    }
}

/// Look the song up unless it's the one already loaded or loading.
pub fn want(
    lyrics: &Arc<Mutex<Lyrics>>,
    title: &str,
    artist: &str,
    duration: f64,
    ctx: &egui::Context,
) {
    let key = format!("{artist}\n{title}");
    {
        let mut l = lyrics.lock().unwrap();
        if l.key == key || title.trim().is_empty() {
            return;
        }
        *l = Lyrics {
            key: key.clone(),
            lines: Vec::new(),
            busy: true,
        };
    }
    let (lyrics, ctx) = (lyrics.clone(), ctx.clone());
    let (title, artist) = (title.to_string(), artist.to_string());
    std::thread::spawn(move || {
        let lines = look_up(&title, &artist, duration).unwrap_or_default();
        let mut l = lyrics.lock().unwrap();
        // The song may have changed while we were asking.
        if l.key == key {
            l.lines = lines;
            l.busy = false;
            ctx.request_repaint();
        }
    });
}

fn look_up(title: &str, artist: &str, duration: f64) -> Option<Vec<(f64, String)>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let (track, artist) = tidy(title, artist);
    let get_json = |url: String| -> Option<Value> {
        agent
            .get(&url)
            .header("User-Agent", "Brim (a Windows hover island)")
            .call()
            .ok()?
            .body_mut()
            .read_json()
            .ok()
    };
    let (t, a) = (
        crate::weather::encode(&track),
        crate::weather::encode(&artist),
    );
    // The exact match needs the length; it's the quickest and surest.
    if duration > 0.0 && !artist.is_empty() {
        let url = format!(
            "https://lrclib.net/api/get?track_name={t}&artist_name={a}&duration={}",
            duration.round()
        );
        if let Some(lines) = get_json(url).and_then(|v| lines_of(&v)) {
            return Some(lines);
        }
    }
    let url = if artist.is_empty() {
        format!("https://lrclib.net/api/search?q={t}")
    } else {
        format!("https://lrclib.net/api/search?track_name={t}&artist_name={a}")
    };
    let found = get_json(url)?;
    best(found.as_array()?, duration).and_then(lines_of)
}

/// Of the search results, one with timed lines and the closest length.
fn best(results: &[Value], duration: f64) -> Option<&Value> {
    results.iter().min_by_key(|v| {
        let timed = v["syncedLyrics"].as_str().is_some_and(|s| !s.is_empty());
        let off = match v["duration"].as_f64() {
            Some(d) if duration > 0.0 => ((d - duration).abs() * 10.0) as u64,
            _ => 0,
        };
        (!timed, off)
    })
}

fn lines_of(v: &Value) -> Option<Vec<(f64, String)>> {
    if let Some(s) = v["syncedLyrics"].as_str().filter(|s| !s.is_empty()) {
        let lines = parse_lrc(s);
        if !lines.is_empty() {
            return Some(lines);
        }
    }
    let plain: Vec<(f64, String)> = v["plainLyrics"]
        .as_str()?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| (-1.0, l.to_string()))
        .collect();
    (!plain.is_empty()).then_some(plain)
}

/// Words that mark a bracket as video or release noise rather than part of the title.
const NOISE: [&str; 12] = [
    "official", "video", "audio", "lyric", "visuali", "remaster", "hd", "4k", "mv", "explicit",
    "clean", "live at",
];

/// The track and artist as LRCLIB knows them, from what a player shows:
/// "Artist - Song (Official Video) [4K]" by "Artist - Topic" → ("Song", "Artist").
fn tidy(title: &str, artist: &str) -> (String, String) {
    let mut artist = artist
        .trim()
        .trim_end_matches(" - Topic")
        .trim()
        .to_string();
    let mut title = title.to_string();
    // Drop bracketed noise, keep brackets that belong to the title.
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut out = String::new();
        let mut rest = title.as_str();
        while let Some(i) = rest.find(open) {
            let Some(j) = rest[i..].find(close) else {
                break;
            };
            let inside = rest[i + 1..i + j].to_lowercase();
            out.push_str(&rest[..i]);
            let feat = inside.starts_with("feat") || inside.starts_with("ft.");
            if !feat && !NOISE.iter().any(|n| inside.contains(n)) {
                out.push_str(&rest[i..=i + j]);
            }
            rest = &rest[i + j + 1..];
        }
        out.push_str(rest);
        title = out;
    }
    // "Song - 2011 Remaster", or "Artist - Song" as video players show it.
    if let Some((left, right)) = title.clone().split_once(" - ") {
        let same = left.trim().eq_ignore_ascii_case(&artist);
        let low = right.to_lowercase();
        if NOISE.iter().any(|n| low.contains(n)) {
            title = left.to_string();
        } else if artist.is_empty() || same {
            artist = left.trim().to_string();
            title = right.to_string();
        }
    }
    // "Song feat. Someone" and "Artist, Other & More": the first name searches best.
    let cut = |s: &str, at: &[&str]| -> String {
        let low = s.to_lowercase();
        let end = at
            .iter()
            .filter_map(|m| low.find(m))
            .min()
            .unwrap_or(s.len());
        s[..end].trim().to_string()
    };
    let title = cut(&title, &[" feat.", " ft.", " featuring "]);
    let artist = cut(&artist, &[" feat.", " ft.", ", ", " & ", " x "]);
    (
        title.split_whitespace().collect::<Vec<_>>().join(" "),
        artist,
    )
}

/// Timed lines from LRC text ("[01:02.50]words"), sorted by time. A line may carry
/// several times; tags like [ar:…] are skipped; empty lines become "♪".
pub fn parse_lrc(text: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            match stamp(&body[..end]) {
                Some(t) => times.push(t),
                None => break, // a tag such as [ar:Name], or words in brackets
            }
            rest = &body[end + 1..];
        }
        let words = match rest.trim() {
            "" => "♪",
            w => w,
        };
        out.extend(times.into_iter().map(|t| (t, words.to_string())));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// "mm:ss", "mm:ss.xx" or "mm:ss:xx" in seconds.
fn stamp(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    let s: f64 = s.trim().replacen(':', ".", 1).parse().ok()?;
    (s < 60.0).then(|| m as f64 * 60.0 + s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_titles() {
        let t = |a: &str, b: &str| tidy(a, b);
        assert_eq!(
            t("Artist - Song (Official Video) [4K]", "Artist - Topic"),
            ("Song".into(), "Artist".into())
        );
        assert_eq!(
            t("Song (feat. Guest) - 2011 Remaster", "Band, Other & More"),
            ("Song".into(), "Band".into())
        );
        assert_eq!(
            t("Song (Acoustic)", "Band"),
            ("Song (Acoustic)".into(), "Band".into())
        );
        assert_eq!(t("Band - Song", ""), ("Song".into(), "Band".into()));
    }

    #[test]
    fn parses_lrc_and_finds_the_line() {
        let l = Lyrics {
            key: String::new(),
            lines: parse_lrc(
                "[ar:Someone]\n[00:05.00]Hello\n[00:10.50][00:20.00]Again\n[00:15.00]\n[01:02:25]Late",
            ),
            busy: false,
        };
        let text: Vec<&str> = l.lines.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(text, ["Hello", "Again", "♪", "Again", "Late"]);
        assert_eq!(l.lines[4].0, 62.25);
        assert!(l.synced());
        assert_eq!(l.current(1.0), None);
        assert_eq!(l.current(10.3), Some(1), "a little early");
        assert_eq!(l.current(16.0), Some(2));
        let plain = Lyrics {
            lines: lines_of(&serde_json::json!({ "plainLyrics": "One\n\nTwo" })).unwrap(),
            ..Default::default()
        };
        assert!(!plain.synced());
        assert_eq!(plain.lines.len(), 2);
    }

    #[test]
    fn picks_timed_and_closest() {
        let r = serde_json::json!([
            { "duration": 200.0, "plainLyrics": "a" },
            { "duration": 260.0, "syncedLyrics": "[00:01.00]b" },
            { "duration": 201.0, "syncedLyrics": "[00:01.00]c" },
        ]);
        let b = best(r.as_array().unwrap(), 200.0).unwrap();
        assert_eq!(b["syncedLyrics"], "[00:01.00]c");
    }

    #[test]
    #[ignore = "network"]
    fn finds_a_known_song() {
        let lines = look_up("Bohemian Rhapsody", "Queen", 355.0).unwrap();
        assert!(lines.len() > 20);
    }
}
