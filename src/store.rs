//! Everything Brim remembers between runs, saved as JSON in
//! %APPDATA%\Brim\state.json. Clipboard images live beside it in `clips\`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::{Accent, Surface};

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipKind {
    Text,
    Link,
    Files,
    Image,
}

/// One clipboard history entry.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Clip {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Copied files or folders (full paths).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// PNG file name inside the clips folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub width: u32,
    pub height: u32,
    pub pinned: bool,
    /// When it was copied (seconds since 1970).
    pub at: u64,
}

impl Clip {
    pub fn text(text: String) -> Self {
        Self { text: Some(text), at: now_secs(), ..Default::default() }
    }
    pub fn files(files: Vec<String>) -> Self {
        Self { files, at: now_secs(), ..Default::default() }
    }

    pub fn kind(&self) -> ClipKind {
        if self.image.is_some() {
            ClipKind::Image
        } else if !self.files.is_empty() {
            ClipKind::Files
        } else if self.text.as_deref().is_some_and(is_link) {
            ClipKind::Link
        } else {
            ClipKind::Text
        }
    }

    /// Same content, ignoring when it was copied and whether it is pinned.
    pub fn same_as(&self, other: &Clip) -> bool {
        self.text == other.text && self.files == other.files && self.image == other.image
    }
}

/// A single web address with nothing else around it.
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty()
        && !t.contains(char::is_whitespace)
        && (t.starts_with("http://") || t.starts_with("https://") || (t.starts_with("www.") && t.len() > 6))
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    #[default]
    Top,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OpenOn {
    #[default]
    Last,
    Music,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Visualizer {
    #[default]
    Pixels,
    Bars,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Progress {
    #[default]
    Wave,
    Line,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MusicBackground {
    #[default]
    Album,
    Plain,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ClipLayout {
    #[default]
    Cards,
    List,
}

/// The card's tabs, in tab-row order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Tab {
    #[default]
    Music,
    Notifications,
    Files,
    Clipboard,
    Widgets,
    Controls,
    Launcher,
    Call,
}

impl Tab {
    pub const ALL: [Tab; 8] =
        [Tab::Music, Tab::Notifications, Tab::Files, Tab::Clipboard, Tab::Widgets, Tab::Controls, Tab::Launcher, Tab::Call];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Music => "Music",
            Tab::Notifications => "Notifications",
            Tab::Files => "Files",
            Tab::Clipboard => "Clipboard",
            Tab::Widgets => "Widgets",
            Tab::Controls => "Controls",
            Tab::Launcher => "Launcher",
            Tab::Call => "Call",
        }
    }

    /// Card height for this tab (rea-notes.md §2, Geometry).
    pub fn height(self) -> f32 {
        match self {
            Tab::Files => 156.0,
            Tab::Launcher => 160.0,
            Tab::Music => 166.0,
            Tab::Call => 176.0,
            Tab::Widgets => 192.0,
            Tab::Clipboard => 196.0,
            Tab::Controls => 204.0,
            Tab::Notifications => 232.0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    // Island
    pub position: Position,
    /// Space between the screen edge and the island, in pixels.
    pub edge_gap: f32,
    pub hover_delay_ms: u32,
    pub open_on: OpenOn,
    pub last_tab: Tab,
    pub slim_when_covered: bool,
    pub hidden: bool,
    // Look
    pub surface: Surface,
    pub accent: Accent,
    pub visualizer: Visualizer,
    pub progress: Progress,
    pub music_background: MusicBackground,
    pub title_in_pill: bool,
    pub reduce_motion: bool,
    /// Use Geist from %APPDATA%\Brim\fonts when it is there.
    pub geist: bool,
    // Pop-ups
    pub notification_pop: bool,
    pub notification_seconds: u32,
    pub volume_hud: bool,
    pub lock_hud: bool,
    // Panels
    pub panels: Vec<Tab>,
    pub notifications: bool,
    pub clip_limit: usize,
    pub clip_hours: u32,
    pub clip_layout: ClipLayout,
    pub record_mic: bool,
    pub record_pc_sound: bool,
    pub launcher: Vec<Option<String>>,
    // Widgets
    pub weather_place: Option<Place>,
    pub fahrenheit: bool,
    pub focus_minutes: u32,
    pub break_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            position: Position::Top,
            edge_gap: 6.0,
            hover_delay_ms: 150,
            open_on: OpenOn::Last,
            last_tab: Tab::Music,
            slim_when_covered: true,
            hidden: false,
            surface: Surface::Black,
            accent: Accent::Pink,
            visualizer: Visualizer::Pixels,
            progress: Progress::Wave,
            music_background: MusicBackground::Album,
            title_in_pill: false,
            reduce_motion: false,
            geist: true,
            notification_pop: true,
            notification_seconds: 5,
            volume_hud: true,
            lock_hud: true,
            panels: Tab::ALL.to_vec(),
            notifications: true,
            clip_limit: 12,
            clip_hours: 10,
            clip_layout: ClipLayout::Cards,
            record_mic: true,
            record_pc_sound: true,
            launcher: vec![None; 6],
            weather_place: None,
            fahrenheit: false,
            focus_minutes: 25,
            break_minutes: 5,
        }
    }
}

impl Settings {
    pub fn panel_on(&self, tab: Tab) -> bool {
        self.panels.contains(&tab)
    }
    pub fn set_panel(&mut self, tab: Tab, on: bool) {
        self.panels.retain(|t| *t != tab);
        if on {
            self.panels.push(tab);
        }
        if self.panels.is_empty() {
            self.panels.push(Tab::Music);
        }
    }
}

/// Something the island announced: a mirrored notification, a saved
/// screenshot or recording, a finished focus session.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(default)]
pub struct LogItem {
    pub kind: LogKind,
    pub app: String,
    /// The sending app's id, when it came from another app.
    pub aumid: String,
    pub title: String,
    pub body: String,
    pub at: u64,
    /// A file, folder or link to open when it is clicked.
    pub open: Option<String>,
    /// The Windows notification id, for mirrored notifications.
    pub note_id: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LogKind {
    #[default]
    Notification,
    Screenshot,
    Recording,
    Focus,
    Phone,
}

pub const LOG_MAX: usize = 24;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    /// The island's announcements, newest first (at most `LOG_MAX`).
    pub log: Vec<LogItem>,
    /// Most recent first.
    pub clips: Vec<Clip>,
    /// File paths, most recently added first.
    pub shelf: Vec<String>,
    pub settings: Settings,
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Brim")
}

pub fn clips_dir() -> PathBuf {
    data_dir().join("clips")
}

impl Store {
    pub fn load() -> Self {
        let mut s: Store = std::fs::read_to_string(data_dir().join("state.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        s.settings.launcher.resize(6, None);
        s.settings.clip_limit = s.settings.clip_limit.clamp(3, 100);
        s
    }

    pub fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            // Write then rename, so a crash mid-write never loses history.
            let tmp = dir.join("state.json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(tmp, dir.join("state.json"));
            }
        }
    }

    /// Put a clip at the front (a repeat moves up and keeps its pin), then trim.
    pub fn push_clip(&mut self, clip: Clip) {
        let mut clip = clip;
        if let Some(i) = self.clips.iter().position(|c| c.same_as(&clip)) {
            clip.pinned = self.clips.remove(i).pinned;
        }
        self.clips.insert(0, clip);
        self.trim_clips(now_secs());
    }

    /// Drop unpinned clips beyond the limit or older than the keep time, with their image files.
    pub fn trim_clips(&mut self, now: u64) -> bool {
        let limit = self.settings.clip_limit;
        let max_age = self.settings.clip_hours as u64 * 3600;
        let mut kept = 0;
        let mut dropped = Vec::new();
        let before = self.clips.len();
        self.clips.retain(|c| {
            if c.pinned {
                return true;
            }
            let old = c.at > 0 && now.saturating_sub(c.at) > max_age;
            kept += 1;
            if kept > limit || old {
                dropped.extend(c.image.clone());
                false
            } else {
                true
            }
        });
        for f in dropped {
            if !self.clips.iter().any(|c| c.image.as_deref() == Some(&f)) {
                let _ = std::fs::remove_file(clips_dir().join(f));
            }
        }
        self.clips.len() != before
    }

    pub fn remove_clip(&mut self, i: usize) {
        let c = self.clips.remove(i);
        if let Some(f) = c.image {
            let _ = std::fs::remove_file(clips_dir().join(f));
        }
    }

    /// Remove every clip that isn't pinned.
    pub fn clear_clips(&mut self) {
        for i in (0..self.clips.len()).rev() {
            if !self.clips[i].pinned {
                self.remove_clip(i);
            }
        }
    }

    pub fn add_log(&mut self, item: LogItem) {
        if let Some(id) = item.note_id {
            self.log.retain(|l| l.note_id != Some(id));
        }
        self.log.insert(0, item);
        self.log.truncate(LOG_MAX);
    }

    pub fn add_to_shelf(&mut self, path: String) {
        self.shelf.retain(|s| s != &path);
        self.shelf.insert(0, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_measured_app() {
        let s = Settings::default();
        assert_eq!(s.hover_delay_ms, 150);
        assert_eq!(s.clip_limit, 12);
        assert_eq!(s.clip_hours, 10);
        assert_eq!(s.notification_seconds, 5);
        assert_eq!(s.edge_gap, 6.0);
    }

    #[test]
    fn old_state_files_still_load() {
        let s: Store = serde_json::from_str(r#"{"clips":[{"text":"hi","pinned":true}],"shelf":["C:\\a.txt"],"settings":{"language":"en"}}"#).unwrap();
        assert_eq!(s.clips[0].text.as_deref(), Some("hi"));
        assert!(s.clips[0].pinned);
        assert_eq!(s.settings.clip_limit, 12);
    }

    #[test]
    fn kinds() {
        assert_eq!(Clip::text("https://example.com/x".into()).kind(), ClipKind::Link);
        assert_eq!(Clip::text("see https://example.com".into()).kind(), ClipKind::Text);
        assert_eq!(Clip::files(vec!["C:\\a".into()]).kind(), ClipKind::Files);
    }

    #[test]
    fn trimming_keeps_pinned_and_drops_old() {
        let mut s = Store::default();
        s.settings.clip_limit = 2;
        s.push_clip(Clip { pinned: true, ..Clip::text("keep".into()) });
        for i in 0..5 {
            s.push_clip(Clip::text(i.to_string()));
        }
        assert_eq!(s.clips.len(), 3);
        assert!(s.clips.iter().any(|c| c.text.as_deref() == Some("keep")));

        let now = now_secs();
        s.clips.push(Clip { at: now - 11 * 3600, ..Clip::text("old".into()) });
        s.settings.clip_limit = 50;
        s.trim_clips(now);
        assert!(!s.clips.iter().any(|c| c.text.as_deref() == Some("old")));
    }

    #[test]
    fn repeats_move_to_the_front() {
        let mut s = Store::default();
        s.push_clip(Clip::text("a".into()));
        s.push_clip(Clip::text("b".into()));
        s.push_clip(Clip::text("a".into()));
        assert_eq!(s.clips.len(), 2);
        assert_eq!(s.clips[0].text.as_deref(), Some("a"));
    }
}
