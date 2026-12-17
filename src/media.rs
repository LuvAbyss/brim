//! Now playing, album art, progress and transport controls through Windows'
//! system media sessions (the same source as the volume flyout). Runs on a
//! background thread so the UI never waits on WinRT calls.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;

#[derive(Clone, Default)]
pub struct MediaState {
    pub available: bool,
    pub title: String,
    pub artist: String,
    /// The player, e.g. "Spotify.exe" or a Store app id.
    pub app: String,
    pub playing: bool,
    /// Position in seconds when `sampled_at` was taken.
    pub position: f64,
    pub duration: f64,
    pub sampled_at: Option<Instant>,
    pub art: Option<Arc<ColorImage>>,
    /// Bumped whenever `art` changes, so the UI re-uploads it.
    pub art_version: u64,
}

impl MediaState {
    /// Position now, moving forward while playing between samples.
    pub fn position_now(&self) -> f64 {
        let extra = match (self.playing, self.sampled_at) {
            (true, Some(t)) => t.elapsed().as_secs_f64(),
            _ => 0.0,
        };
        (self.position + extra).min(self.duration.max(0.0))
    }

    pub fn app_name(&self) -> String {
        let a = self.app.rsplit('!').next().unwrap_or(&self.app);
        let a = a.trim_end_matches(".exe");
        let mut c = a.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    }
}

pub enum MediaCmd {
    Toggle,
    Next,
    Prev,
    /// Seek to this many seconds.
    Seek(f64),
}

const TICKS: f64 = 10_000_000.0; // WinRT TimeSpan units per second

/// Settings → Island → Music from: 0 every app, 1 only the listed apps, 2 all but
/// them; and the list, comma separated ("Spotify, foobar2000").
pub static FILTER: Mutex<(u8, String)> = Mutex::new((0, String::new()));

/// May this player (its app id, like "Spotify.exe" or "…!Chrome") take the music card?
pub fn allowed(app: &str, mode: u8, list: &str) -> bool {
    let app = app.to_ascii_lowercase();
    let listed = list
        .split(',')
        .map(|n| n.trim().to_ascii_lowercase())
        .filter(|n| !n.is_empty())
        .any(|n| app.contains(&n));
    match mode {
        1 => listed,
        2 => !listed,
        _ => true,
    }
}

/// The session the card follows: Windows' current one, or with a filter the first allowed.
fn pick(m: &Manager) -> Option<Session> {
    let (mode, list) = FILTER.lock().unwrap().clone();
    let ok = |s: &Session| {
        s.SourceAppUserModelId()
            .is_ok_and(|id| allowed(&id.to_string_lossy(), mode, &list))
    };
    let current = m.GetCurrentSession().ok();
    if mode == 0 || current.as_ref().is_some_and(ok) {
        return current;
    }
    let all = m.GetSessions().ok()?;
    (0..all.Size().ok()?)
        .filter_map(|i| all.GetAt(i).ok())
        .find(ok)
}

pub fn spawn(state: Arc<Mutex<MediaState>>, rx: Receiver<MediaCmd>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut manager: Option<Manager> = None;
        let mut art_key = String::new();
        let mut art_tries = 0;
        loop {
            if manager.is_none() {
                manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
            }
            let session = manager.as_ref().and_then(pick);

            match session.as_ref().and_then(|s| read(s).ok()) {
                Some(mut new) => {
                    // Fetch art once per track; players sometimes attach it a moment late.
                    let key = format!("{}\u{1}{}", new.title, new.artist);
                    if key != art_key {
                        art_key = key;
                        art_tries = 0;
                    }
                    let mut cur = state.lock().unwrap();
                    if key_changed(&cur, &new) {
                        cur.art = None;
                    }
                    let need_art = cur.art.is_none() && art_tries < 4;
                    new.art = cur.art.clone();
                    new.art_version = cur.art_version;
                    let changed =
                        key_changed(&cur, &new) || cur.playing != new.playing || !cur.available;
                    *cur = new;
                    drop(cur);
                    if need_art {
                        art_tries += 1;
                        if let Some(img) = session.as_ref().and_then(|s| read_art(s)) {
                            let mut cur = state.lock().unwrap();
                            cur.art = Some(Arc::new(img));
                            cur.art_version += 1;
                            ctx.request_repaint();
                        }
                    }
                    if changed {
                        ctx.request_repaint();
                    }
                }
                None => {
                    let mut cur = state.lock().unwrap();
                    if cur.available {
                        *cur = MediaState {
                            art_version: cur.art_version,
                            ..Default::default()
                        };
                        ctx.request_repaint();
                    }
                }
            }

            match rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(cmd) => {
                    if let Some(s) = &session {
                        let _ = match cmd {
                            MediaCmd::Toggle => {
                                s.TryTogglePlayPauseAsync().and_then(|op| op.join())
                            }
                            MediaCmd::Next => s.TrySkipNextAsync().and_then(|op| op.join()),
                            MediaCmd::Prev => s.TrySkipPreviousAsync().and_then(|op| op.join()),
                            MediaCmd::Seek(secs) => s
                                .TryChangePlaybackPositionAsync((secs * TICKS) as i64)
                                .and_then(|op| op.join()),
                        };
                        // Give the player a moment, then show the new state promptly.
                        std::thread::sleep(Duration::from_millis(150));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

fn key_changed(a: &MediaState, b: &MediaState) -> bool {
    a.title != b.title || a.artist != b.artist
}

fn read(s: &Session) -> windows::core::Result<MediaState> {
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
    let tl = s.GetTimelineProperties()?;
    let start = tl.StartTime()?.duration as f64 / TICKS;
    let end = tl.EndTime()?.duration as f64 / TICKS;
    let mut position = tl.Position()?.duration as f64 / TICKS - start;
    // The player reports position as of its last update; catch up to now.
    if playing {
        let updated = tl.LastUpdatedTime()?.universal_time;
        let now = filetime_now();
        if updated > 0 && now > updated {
            position += (now - updated) as f64 / TICKS;
        }
    }
    Ok(MediaState {
        available: true,
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        app: s.SourceAppUserModelId()?.to_string_lossy(),
        playing,
        position: position.max(0.0),
        duration: (end - start).max(0.0),
        sampled_at: Some(Instant::now()),
        art: None,
        art_version: 0,
    })
}

fn read_art(s: &Session) -> Option<ColorImage> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    crate::images::decode_bytes(&bytes, 256)
}

/// Now as a Windows FILETIME (100 ns ticks since 1601), the clock WinRT DateTime uses.
fn filetime_now() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn music_from_filter() {
        assert!(super::allowed("Spotify.exe", 0, ""));
        assert!(super::allowed("Spotify.exe", 1, "spotify, foobar2000"));
        assert!(!super::allowed("MSEdge", 1, "spotify, foobar2000"));
        assert!(!super::allowed("Chrome", 2, "Chrome"));
        assert!(super::allowed("Spotify.exe", 2, "Chrome"));
        assert!(
            !super::allowed("Spotify.exe", 1, " , "),
            "an empty list allows nothing"
        );
    }
}
