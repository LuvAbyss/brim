//! Everything Brim remembers between runs, saved as JSON in
//! %APPDATA%\Brim\state.json. Clipboard images live beside it in `clips\`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::{Accent, Surface};

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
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
        Self {
            text: Some(text),
            at: now_secs(),
            ..Default::default()
        }
    }
    pub fn files(files: Vec<String>) -> Self {
        Self {
            files,
            at: now_secs(),
            ..Default::default()
        }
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
        && (t.starts_with("http://")
            || t.starts_with("https://")
            || (t.starts_with("www.") && t.len() > 6))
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
    Left,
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
    Pixels,
    Comet,
    SongShape,
    #[serde(alias = "line")]
    Simple,
    Hearts,
}

impl Progress {
    pub const ALL: [Progress; 6] = [
        Self::Wave,
        Self::Pixels,
        Self::Comet,
        Self::SongShape,
        Self::Simple,
        Self::Hearts,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Wave => "Wave",
            Self::Pixels => "Pixels",
            Self::Comet => "Comet",
            Self::SongShape => "Song shape",
            Self::Simple => "Simple",
            Self::Hearts => "Hearts",
        }
    }
}

/// How hard the island works at its animations.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    /// Springy, drawn at the display's full rate.
    #[default]
    Fluid,
    /// A gentler spring at 60 frames a second.
    Balanced,
    /// No bounce, 30 frames a second, slower ambient motion.
    BatterySaver,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AnimSpeed {
    Relaxed,
    #[default]
    Normal,
    Quick,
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
    Web,
    Notifications,
    Files,
    Clipboard,
    Widgets,
    Controls,
    Launcher,
    Deck,
    Call,
}

impl Tab {
    pub const ALL: [Tab; 10] = [
        Tab::Music,
        Tab::Web,
        Tab::Notifications,
        Tab::Files,
        Tab::Clipboard,
        Tab::Widgets,
        Tab::Controls,
        Tab::Launcher,
        Tab::Deck,
        Tab::Call,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Music => crate::i18n::tr("Music"),
            Tab::Web => crate::i18n::tr("Web"),
            Tab::Notifications => crate::i18n::tr("Notifications"),
            Tab::Files => crate::i18n::tr("Files"),
            Tab::Clipboard => crate::i18n::tr("Clipboard"),
            Tab::Widgets => crate::i18n::tr("Widgets"),
            Tab::Controls => crate::i18n::tr("Controls"),
            Tab::Launcher => crate::i18n::tr("Launcher"),
            Tab::Deck => crate::i18n::tr("Phone"),
            Tab::Call => crate::i18n::tr("Call"),
        }
    }

    /// Card height for this tab (rea-notes.md §2, Geometry).
    pub fn height(self) -> f32 {
        match self {
            Tab::Files => 156.0,
            Tab::Launcher => 160.0,
            Tab::Music => 166.0,
            Tab::Call => 176.0,
            Tab::Deck => 216.0,
            Tab::Widgets => 192.0,
            Tab::Clipboard => 196.0,
            Tab::Controls => 204.0,
            Tab::Web | Tab::Notifications => 232.0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct AppRule {
    /// The program's name, like "Code" or "Photoshop" (matched without case).
    pub app: String,
    pub what: RuleAction,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RuleAction {
    #[default]
    Show,
    Slim,
    Hide,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    // Island
    pub position: Position,
    /// Space between the screen edge and the island, in pixels.
    pub edge_gap: f32,
    /// At the top, sit flush against the screen edge like a notch.
    pub notch: bool,
    /// Which screen: 0 is the main one, then Screen 1, 2… in Windows' order.
    pub screen: usize,
    /// An island wherever the pointer is, instead of on `screen`.
    pub every_screen: bool,
    pub hover_delay_ms: u32,
    pub open_on: OpenOn,
    pub last_tab: Tab,
    pub slim_when_covered: bool,
    /// Hide the island while a game, video or slideshow runs full screen.
    pub hide_fullscreen: bool,
    /// Take notices from scripts at http://127.0.0.1:47823/notify.
    pub notify_endpoint: bool,
    pub notify_port: u16,
    /// Music from: 0 every app, 1 only `music_apps`, 2 all but them.
    pub music_from: u8,
    pub music_apps: String,
    /// The wheel over the island goes the other way.
    pub reverse_scroll: bool,
    /// Apps that never light the sensor dot, comma separated.
    pub sensor_ignore: String,
    /// Nothing on screen at rest until the pointer finds the island.
    pub hidden_until_hover: bool,
    /// The site the Website check widget watches.
    pub site_check: String,
    /// The Currency rates widget's pairs, like "USD EUR, EUR VND".
    pub currencies: String,
    /// A calendar's private .ics address, for the Up next widget. Kept only here.
    pub calendar_url: String,
    /// What the Ping widget pings ("host" or "host:port"); empty is Cloudflare.
    pub ping_to: String,
    /// Pop up when a Bluetooth device connects or disconnects.
    pub bluetooth_hud: bool,
    /// The Prices widget's symbols, like "AAPL, BTC, EURUSD".
    pub tickers: String,
    /// CPU and GPU temperatures in °F.
    pub temp_f: bool,
    /// Say a dropped photo's or video's size, length and file size.
    pub media_info_on_drop: bool,
    /// Folders an editor renders into, separated by semicolons.
    pub export_dirs: String,
    /// Warn when a photo or video editor is in front with Night light on.
    pub night_light_warning: bool,
    /// In full-screen games, a slim strip of readings instead of hiding.
    pub gamer_overlay: bool,
    /// The strip over every full-screen app, not only games.
    pub overlay_any_fullscreen: bool,
    /// The strip all the time.
    pub overlay_everywhere: bool,
    /// What the strip shows, in order: cpu, gpu, ram, down, up, clock.
    pub overlay_show: Vec<String>,
    /// A thin bar under each percentage.
    pub overlay_bars: bool,
    /// Behind the strip: 0 black, 1 the island's own surface (glass), 2 none.
    pub overlay_bg: u8,
    /// Notifications show the time they came in rather than how long ago.
    pub clock_times: bool,
    /// Per-app rules: while this app is in front, the island shows as usual,
    /// rests slim, or hides.
    pub app_rules: Vec<AppRule>,
    /// In a call that overlaps a calendar event, the pill says how long is left.
    pub meeting_clock: bool,
    /// Everything Brim draws, scaled (0.9 to 1.3).
    pub size: f32,
    /// The open card on top of `size` (0.9 to 1.3); the resting pill keeps `size`.
    pub open_size: f32,
    /// A Twitch channel whose chat to read (name or link); empty is off.
    pub twitch_channel: String,
    /// New chat messages show on the closed island for a few seconds.
    pub chat_on_island: bool,
    /// Show OBS's recording and streaming in the pill.
    pub obs_on: bool,
    /// Read OBS's port and password from its own settings on this PC.
    pub obs_auto: bool,
    pub obs_port: u16,
    /// Kept here in plain text, like OBS keeps it; only used with obs_auto off.
    pub obs_password: String,
    /// Coding agents (Claude Code and others through /agent) on the island.
    pub agents_on: bool,
    /// A notice when an agent ends its turn, not only when it needs you.
    pub agents_finished: bool,
    /// The Weather widget with a sky-coloured background.
    pub weather_colourful: bool,
    /// On the left or right side: where, from the top (0) to the bottom (1).
    pub side_height: f32,
    /// At the top: 0 centre, 1 left, 2 right.
    pub top_align: u8,
    pub reminder_sound: ReminderSound,
    /// 0 follows Windows, 1 is 12-hour, 2 is 24-hour.
    pub time_format: u8,
    /// Up to three cities the Clock widget shows beside your own time.
    pub world_cities: Vec<String>,
    /// Network speeds in megabits a second.
    pub net_bits: bool,
    /// Where the Photos widget looks; empty is the Pictures folder.
    pub photos_folder: String,
    /// Desktop tiles and the day clock can't be dragged.
    pub lock_desk: bool,
    /// Tiles pinned to the desktop, and where each sits.
    pub desk_widgets: Vec<DeskWidget>,
    /// The Widgets tab's four tiles, in order.
    pub widgets: Vec<crate::tabs::tiles::Widget>,
    /// What the Countdown widget counts to, and the day ("2026-12-25").
    pub countdown_label: String,
    pub countdown_date: String,
    /// The day clock on the desktop: style, scale, colour and where it was left (points).
    pub day_clock: bool,
    pub day_clock_style: crate::desktop::DayClockStyle,
    pub day_clock_size: f32,
    pub day_clock_color: [u8; 3],
    pub day_clock_at: Option<[f32; 2]>,
    /// A pet in the resting island when nothing else is on.
    pub pet: Option<crate::pet::Pet>,
    pub hidden: bool,
    // Look
    pub surface: Surface,
    pub accent: Accent,
    pub visualizer: Visualizer,
    pub progress: Progress,
    pub music_background: MusicBackground,
    pub title_in_pill: bool,
    pub reduce_motion: bool,
    pub motion: Motion,
    pub anim_speed: AnimSpeed,
    /// Corner roundness of the pill and card, 0 (square) to 1 (fully round).
    pub corners: f32,
    /// Pop-ups and reminders stay twice as long.
    pub keep_notices_longer: bool,
    /// Secondary text drawn brighter.
    pub high_contrast: bool,
    /// Use Geist from %APPDATA%\Brim\fonts when it is there.
    /// Old saves: Geist on or off. Kept to carry an "off" over into `font`.
    pub geist: bool,
    /// One of main::FONTS, or "" for Segoe UI.
    pub font: String,
    // Pop-ups
    pub notification_pop: bool,
    pub notification_seconds: u32,
    pub volume_hud: bool,
    /// Take the volume keys so the Windows volume pop-up doesn't show.
    pub hide_volume_popup: bool,
    /// Draw on the processor (WARP) instead of the graphics card; read at startup.
    pub draw_on_cpu: bool,
    /// Brim's Alt+Tab in place of Windows' own.
    pub alttab_on: bool,
    /// Brim's own taskbar along the bottom of the main screen.
    pub brim_taskbar: bool,
    /// 0 notch on the bottom edge, 1 pill just above it.
    pub bar_style: u8,
    /// Where Brim's taskbar runs: 0 along the bottom, 1 down the left, 2 down the right.
    pub bar_position: u8,
    /// Program files pinned to Brim's taskbar, in order.
    pub bar_pins: Vec<String>,
    /// The Start button and the Windows key open Brim's own Start.
    pub brim_start: bool,
    /// Apps pinned in Brim's Start, as their app-list ids, in order.
    pub start_pins: Vec<String>,
    /// The bar's icons grow under the pointer.
    pub dock_effect: bool,
    /// Brim's taskbar steps aside while a maximized window is in front.
    pub bar_hide_max: bool,
    /// Resting on an app on Brim's taskbar shows its windows.
    pub bar_previews: bool,
    /// A Brim taskbar on every screen, not just the main one.
    pub bar_every_screen: bool,
    /// With a bar on every screen, each shows only the apps open on its screen.
    pub bar_own_apps: bool,
    /// Every tray icon on the taskbar, none behind the arrow.
    pub bar_tray_all: bool,
    /// Win+1 to Win+0 bring forward the app at that place on Brim's taskbar.
    pub win_numbers: bool,
    /// How big the icon under the pointer grows, in percent.
    pub dock_size: u32,
    /// Take Windows' taskbar off the screen while Brim runs.
    pub hide_taskbar: bool,
    /// Let Windows' taskbar auto-hide while the island is on a side.
    pub taskbar_autohide_side: bool,
    /// The user's own taskbar auto-hide from before Brim changed it.
    pub taskbar_autohide_was: Option<bool>,
    /// 0 ring, 1 fan, 2 Flip 3D.
    pub alttab_style: u8,
    /// One of `i18n::LANGS`' codes, or "" for Windows' display language.
    pub language: String,
    pub lock_hud: bool,
    /// One shortcut per entry of `tray::KEYS`, like "Ctrl + Alt + N".
    pub hotkeys: Vec<String>,
    /// Pop-ups for brightness, battery and sound output changes.
    pub system_hud: bool,
    /// Live activities in the resting island.
    pub call_activity: bool,
    pub download_activity: bool,
    pub sensor_dot: bool,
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
    /// Show the song's current lyric line in the resting pill.
    pub lyrics_in_pill: bool,
    /// Blur strength of the see-through surfaces, 0..100 %.
    pub glass_blur: u32,
    /// The Web tab's sites.
    pub web_sites: Vec<Site>,
    /// Unpacked extension folders loaded into the Web tab's site windows.
    pub web_extensions: Vec<String>,
    /// Tabs this settings file has already been offered; newer tabs get switched on once.
    /// Files from before this field existed knew the first eight tabs.
    #[serde(default = "first_tabs")]
    pub known_tabs: Vec<Tab>,
    /// The phone remote (`deck.rs`) is serving.
    pub deck_on: bool,
    /// Phones allowed to use the remote.
    pub deck_phones: Vec<DeckPhone>,
    /// A video of your own behind the desktop icons (`wallpaper.rs`).
    pub wallpaper_on: bool,
    pub wallpaper_video: String,
    /// Degrees around the colour wheel, 0..360.
    pub wallpaper_hue: f32,
    /// 0..2; 1 as made.
    pub wallpaper_saturation: f32,
    /// -1..1; 0 as made.
    pub wallpaper_brightness: f32,
    /// 0..2; 1 as made.
    pub wallpaper_contrast: f32,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct DeckPhone {
    pub id: String,
    pub name: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            position: Position::Top,
            edge_gap: 6.0,
            notch: false,
            screen: 0,
            every_screen: false,
            hover_delay_ms: 150,
            open_on: OpenOn::Last,
            last_tab: Tab::Music,
            slim_when_covered: true,
            widgets: {
                use crate::tabs::tiles::Widget;
                vec![Widget::Today, Widget::Focus, Widget::Weather, Widget::Stats]
            },
            countdown_label: String::new(),
            desk_widgets: Vec::new(),
            lock_desk: false,
            reminder_sound: ReminderSound::UntilAnswered,
            hide_fullscreen: true,
            notify_endpoint: false,
            notify_port: crate::hook::PORT,
            music_from: 0,
            music_apps: String::new(),
            reverse_scroll: false,
            sensor_ignore: String::new(),
            hidden_until_hover: false,
            site_check: String::new(),
            currencies: "USD EUR".into(),
            calendar_url: String::new(),
            ping_to: String::new(),
            bluetooth_hud: true,
            tickers: "AAPL, BTC, EURUSD".into(),
            temp_f: false,
            media_info_on_drop: true,
            export_dirs: String::new(),
            night_light_warning: true,
            gamer_overlay: false,
            overlay_any_fullscreen: false,
            overlay_everywhere: false,
            overlay_show: ["cpu", "gpu", "ram", "down", "clock"]
                .map(String::from)
                .to_vec(),
            overlay_bars: false,
            overlay_bg: 0,
            clock_times: false,
            app_rules: Vec::new(),
            meeting_clock: true,
            size: 1.0,
            open_size: 1.0,
            twitch_channel: String::new(),
            chat_on_island: true,
            obs_on: false,
            obs_auto: true,
            obs_port: 4455,
            obs_password: String::new(),
            agents_on: false,
            agents_finished: true,
            weather_colourful: false,
            side_height: 0.5,
            top_align: 0,
            time_format: 0,
            world_cities: Vec::new(),
            net_bits: false,
            photos_folder: String::new(),
            countdown_date: String::new(),
            day_clock: false,
            day_clock_style: Default::default(),
            day_clock_size: 1.0,
            day_clock_color: [255, 255, 255],
            day_clock_at: None,
            pet: None,
            hidden: false,
            surface: Surface::Black,
            accent: Accent::SakuraPink,
            visualizer: Visualizer::Pixels,
            progress: Progress::Wave,
            music_background: MusicBackground::Album,
            title_in_pill: false,
            reduce_motion: false,
            motion: Motion::Fluid,
            anim_speed: AnimSpeed::Normal,
            corners: 1.0,
            keep_notices_longer: false,
            high_contrast: false,
            geist: true,
            font: "Geist".into(),
            notification_pop: true,
            notification_seconds: 5,
            volume_hud: true,
            hide_volume_popup: false,
            draw_on_cpu: false,
            alttab_on: false,
            brim_taskbar: false,
            bar_style: 0,
            bar_position: 0,
            bar_pins: Vec::new(),
            brim_start: false,
            start_pins: Vec::new(),
            dock_effect: false,
            bar_hide_max: false,
            bar_previews: true,
            bar_every_screen: false,
            bar_own_apps: true,
            bar_tray_all: false,
            win_numbers: true,
            dock_size: 160,
            hide_taskbar: false,
            taskbar_autohide_side: false,
            taskbar_autohide_was: None,
            alttab_style: 0,
            language: String::new(),
            lock_hud: true,
            hotkeys: crate::tray::KEYS.iter().map(|k| k.0.to_string()).collect(),
            system_hud: true,
            call_activity: true,
            download_activity: true,
            sensor_dot: true,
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
            lyrics_in_pill: true,
            glass_blur: 50,
            web_extensions: Vec::new(),
            web_sites: vec![
                Site {
                    name: "YT Music".into(),
                    url: "https://music.youtube.com".into(),
                },
                Site {
                    name: "YouTube".into(),
                    url: "https://www.youtube.com".into(),
                },
                Site {
                    name: "Spotify".into(),
                    url: "https://open.spotify.com".into(),
                },
            ],
            known_tabs: Tab::ALL.to_vec(),
            deck_on: false,
            deck_phones: Vec::new(),
            wallpaper_on: false,
            wallpaper_video: String::new(),
            wallpaper_hue: 0.0,
            wallpaper_saturation: 1.0,
            wallpaper_brightness: 0.0,
            wallpaper_contrast: 1.0,
        }
    }
}

fn first_tabs() -> Vec<Tab> {
    Tab::ALL
        .into_iter()
        .filter(|t| *t != Tab::Web && *t != Tab::Deck)
        .collect()
}

/// A site on the Web tab.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Site {
    pub name: String,
    pub url: String,
}

impl Settings {
    /// Switch on tabs added since this settings file was written.
    pub fn offer_new_tabs(&mut self) {
        for t in Tab::ALL {
            if !self.known_tabs.contains(&t) {
                self.known_tabs.push(t);
                if !self.panels.contains(&t) {
                    self.panels.push(t);
                }
            }
        }
    }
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
    Reminder,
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
    /// The To do widget's list and the Note widget's text.
    pub todos: Vec<Todo>,
    pub note: String,
    /// Saved texts, copied with one click from the Clipboard tab.
    pub snippets: Vec<String>,
    /// Pending reminders, soonest first.
    pub reminders: Vec<Reminder>,
    pub settings: Settings,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
pub struct DeskWidget {
    pub widget: crate::tabs::tiles::Widget,
    pub at: [f32; 2],
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Todo {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Reminder {
    pub title: String,
    /// When it is due (seconds since 1970).
    pub due: u64,
    /// When it was set, for the countdown ring.
    #[serde(default)]
    pub set_at: u64,
}

/// What a due reminder sounds like.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ReminderSound {
    /// A chime every 15 seconds for up to a minute, until Snooze or Done.
    #[default]
    UntilAnswered,
    Once,
    Off,
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Brim")
}

pub fn clips_dir() -> PathBuf {
    data_dir().join("clips")
}

impl Store {
    pub fn load() -> Self {
        let path = data_dir().join("state.json");
        let text = std::fs::read_to_string(&path).ok();
        let parsed = text.as_deref().map(serde_json::from_str::<Store>);
        if let Some(Err(_)) = &parsed {
            // Unreadable (hand-edited, or from a newer Brim): keep it aside before defaults get saved over it.
            let _ = std::fs::copy(&path, path.with_extension("json.unreadable"));
        }
        let mut s: Store = parsed.and_then(Result::ok).unwrap_or_default();
        s.settings.launcher.resize(6, None);
        s.settings.clip_limit = s.settings.clip_limit.clamp(3, 100);
        s.settings.glass_blur = s.settings.glass_blur.min(100);
        // Shortcuts added since this file was saved get their defaults.
        let keys = &crate::tray::KEYS;
        if !s.settings.geist {
            // Saved before the font list, with Geist turned off.
            s.settings.font.clear();
            s.settings.geist = true;
        }
        s.settings.hotkeys.truncate(keys.len());
        let have = s.settings.hotkeys.len();
        s.settings
            .hotkeys
            .extend(keys[have..].iter().map(|k| k.0.to_string()));
        s.settings.offer_new_tabs();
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
    fn new_tabs_are_offered_once() {
        let mut s: Settings = serde_json::from_str(r#"{"panels":["music","files"]}"#).unwrap();
        s.offer_new_tabs();
        assert!(s.panel_on(Tab::Web) && !s.panel_on(Tab::Clipboard));
        s.set_panel(Tab::Web, false);
        s.offer_new_tabs();
        assert!(!s.panel_on(Tab::Web));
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
        assert_eq!(
            Clip::text("https://example.com/x".into()).kind(),
            ClipKind::Link
        );
        assert_eq!(
            Clip::text("see https://example.com".into()).kind(),
            ClipKind::Text
        );
        assert_eq!(Clip::files(vec!["C:\\a".into()]).kind(), ClipKind::Files);
    }

    #[test]
    fn trimming_keeps_pinned_and_drops_old() {
        let mut s = Store::default();
        s.settings.clip_limit = 2;
        s.push_clip(Clip {
            pinned: true,
            ..Clip::text("keep".into())
        });
        for i in 0..5 {
            s.push_clip(Clip::text(i.to_string()));
        }
        assert_eq!(s.clips.len(), 3);
        assert!(s.clips.iter().any(|c| c.text.as_deref() == Some("keep")));

        let now = now_secs();
        s.clips.push(Clip {
            at: now - 11 * 3600,
            ..Clip::text("old".into())
        });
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

#[cfg(test)]
mod state_file {
    #[test]
    #[ignore = "reads the file named in BRIM_STATE"]
    fn parses() {
        let text = std::fs::read_to_string(std::env::var("BRIM_STATE").unwrap()).unwrap();
        if let Err(e) = serde_json::from_str::<super::Store>(&text) {
            panic!("{e}");
        }
    }
}
