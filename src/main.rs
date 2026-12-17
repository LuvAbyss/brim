//! Brim: a hover island for the top (or right side) of a Windows screen.
//!
//! At rest it is a slim strip, or a small pill showing what's playing, a
//! recording or a focus timer. Rest the pointer on it and it grows into a
//! 400-pixel card with tabs: Music, Notifications, Files, Clipboard, Widgets,
//! Controls, Launcher and Call. A separate window holds the settings.
//!
//! The island lives in one transparent, always-on-top window. The window is
//! clipped to the island's shape, so clicks anywhere else go straight
//! through; a background thread watches the cursor to know when to open.

#![windows_subsystem = "windows"]

mod agents;
mod alttab;
mod audio;
mod backdrop;
mod bar;
mod bar_preview;
mod camera;
mod chat;
mod deck;
mod desktop;
mod fps;
mod hook;
mod hw;
mod i18n;
mod icons;
mod ics;
mod images;
mod island;
mod logo;
mod lyrics;
mod lyrics_win;
mod media;
mod notify;
mod notify_area;
mod obs;
mod pet;
mod phone;
mod probe;
mod recorder;
mod reminder;
mod screentime;
mod settings_win;
mod stats;
mod store;
mod start;
mod sys;
mod tabs;
mod taskbar;
mod theme;
mod tray;
mod ui;
mod wallpaper;
mod weather;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, TextureHandle, Vec2};
use images::Images;
use media::{MediaCmd, MediaState};
use notify::{NotifyCmd, NotifyState};
use store::{Clip, LogItem, LogKind, Store, Tab};
use weather::{WeatherCmd, WeatherState};

/// The "app" of Brim's Night light warning, which gets a Turn off button.
pub const NIGHT_LIGHT_APP: &str = "Night light";

/// Things finished off the UI thread, picked up on the next frame.
pub enum Inbox {
    ShelfFiles(Vec<String>),
    LauncherSlot(usize, String),
    WallpaperVideo(String),
    WebExtension(String),
    Screenshot(Result<PathBuf, String>),
    ClipImage(Clip),
    /// A Web tab site's icon finished downloading.
    SiteIcon(String),
    /// A dropped photo or video's size, length and file size.
    MediaInfo(String),
    /// A script posted a notice to the local endpoint.
    Notice(store::LogItem),
    Agent(hook::AgentEvent),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipFilter {
    All,
    Text,
    Links,
    Files,
    Images,
    Pinned,
    Snippets,
}

/// A short message in the resting pill (volume, lock keys, a saved file).
#[derive(Clone, PartialEq, Debug)]
pub enum Hud {
    Volume,
    Lock(&'static str, bool),
    Brightness,
    /// Percent, charging.
    Battery(u8, bool),
    Message(icons::Icon, String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FocusPhase {
    Idle,
    Focus,
    Break,
}

/// The Pomodoro-style focus timer on the Widgets tab.
pub struct Focus {
    pub phase: FocusPhase,
    /// When the running phase ends.
    pub ends: Option<Instant>,
    /// Time left while paused.
    pub paused: Option<Duration>,
    /// Length of the current phase.
    pub total: Duration,
}

impl Focus {
    pub fn left(&self) -> Duration {
        match (self.ends, self.paused) {
            (_, Some(p)) => p,
            (Some(e), None) => e.saturating_duration_since(Instant::now()),
            _ => self.total,
        }
    }
    pub fn running(&self) -> bool {
        self.ends.is_some() && self.paused.is_none()
    }
}

/// Shared with the cursor-watching thread.
#[derive(Default)]
pub struct Watch {
    /// Where hovering opens the island, in physical screen pixels.
    pub zone: Mutex<Option<egui::Rect>>,
    pub inside: AtomicBool,
    pub covered: AtomicBool,
    /// A game, video or slideshow runs full screen (Windows' own "busy" state).
    pub fullscreen: AtomicBool,
    /// A full-screen Direct3D app, a game, is in front.
    pub game: AtomicBool,
    /// The app in front, by name, for per-app rules.
    pub front: Mutex<String>,
    /// Bluetooth devices that report a charge: (name, percent). None until read.
    pub devices: Mutex<Option<Vec<(String, u8)>>>,
    pub caps: AtomicBool,
    pub num: AtomicBool,
    pub scroll: AtomicBool,
    /// Brightness + 1 (0 = unknown), from the power plan.
    pub brightness: AtomicU32,
    /// Battery: percent | charging << 8 | present << 9 (0 = not read yet).
    pub battery: AtomicU32,
    /// Another app is using the microphone / camera.
    pub mic_busy: AtomicBool,
    pub cam_busy: AtomicBool,
    /// The browser download in progress: name and bytes so far.
    pub download: Mutex<Option<(String, u64)>>,
}

pub struct Brim {
    store: Store,
    images: Images,
    /// The blurred screen behind see-through surfaces, and how bright it is.
    backdrop: backdrop::Backdrop,
    backdrop_tex: Option<(u64, egui::TextureHandle)>,
    backdrop_lum: f32,
    lyrics: Arc<Mutex<lyrics::Lyrics>>,
    /// The fullscreen lyrics window is open.
    lyrics_open: bool,

    media: Arc<Mutex<MediaState>>,
    media_tx: Sender<MediaCmd>,
    art_version: u64,
    art: Option<TextureHandle>,
    art_glow: Option<TextureHandle>,
    paused_since: Option<Instant>,

    notify: Arc<Mutex<NotifyState>>,
    notify_on: Arc<AtomicBool>,
    notify_tx: Sender<NotifyCmd>,
    /// The log entry popped on the closed island, and when.
    pop: Option<(LogItem, Instant)>,

    weather: Arc<Mutex<WeatherState>>,
    weather_tx: Sender<WeatherCmd>,

    audio: audio::Audio,
    hw: hw::Hw,
    stats: Arc<Mutex<stats::Stats>>,
    want_stats: Arc<AtomicBool>,
    /// Twitch chat being read, for the island.
    chat: Arc<Mutex<chat::Chat>>,
    /// Coding agent sessions heard through /agent, and whether Claude Code has our hooks (read once).
    agents: Vec<agents::Session>,
    claude_hooked: Option<bool>,
    /// OBS's state, where to reach it, commands for it, and when the target was last worked out.
    obs: Arc<Mutex<obs::Obs>>,
    obs_target: Arc<Mutex<obs::Target>>,
    obs_tx: Sender<obs::ObsCmd>,
    obs_checked: Option<Instant>,

    clipboard: Option<arboard::Clipboard>,
    clip_seq: u32,
    clip_filter: ClipFilter,
    clip_scroll: f32,
    copied: Option<(usize, Instant)>,
    /// The new snippet being typed, and the snippet just copied.
    snippet_draft: Option<String>,
    /// Settings → Keys is waiting for a new shortcut for this entry of KEYS.
    key_recording: Option<usize>,
    /// Widgets tab: a to-do being typed, the note being edited, the photo shown.
    todo_draft: Option<String>,
    /// The Calculator widget's line.
    calc: String,
    /// How far the Spinning record widget has turned, in radians.
    record_turn: f32,
    note_editing: bool,
    note_focused: bool,
    photos: tabs::tiles::PhotoShelf,
    /// Desktop windows by title, and the pixel size their frame and shape were last set for.
    desk_shapes: std::collections::HashMap<String, [i32; 2]>,
    /// Windows' own "Animation effects" switch, read at start.
    windows_animates: bool,
    /// A due reminder's first and latest chime.
    chimes: Option<(Instant, Instant)>,
    snippet_copied: Option<(usize, Instant)>,
    trimmed_at: Instant,

    shelf_selected: Option<usize>,
    shelf_scroll: f32,
    share: Option<phone::Share>,
    share_error: Option<String>,
    share_downloads: usize,
    deck: Option<deck::Deck>,
    /// The live wallpaper's player, while it's on.
    wall: Option<wallpaper::Wall>,
    /// Counts the front app's frames while the overlay shows FPS.
    fps: Option<fps::Fps>,
    /// Allow… was pressed this run; the group counts from the next sign-in.
    fps_asked: bool,
    /// Brim's Alt+Tab, while it's up.
    switcher: Option<alttab::Switcher>,
    deck_error: Option<String>,

    camera: Option<camera::Camera>,
    camera_frame: u64,
    mic_test_until: Option<Instant>,

    recording: Option<recorder::Recording>,
    focus: Focus,
    hud: Option<(Hud, Instant)>,
    seen_volume_change: Option<Instant>,
    lock_keys: (bool, bool, bool),
    /// Last seen brightness and battery (as packed by the watcher) and sound output.
    seen_brightness: u32,
    seen_battery: u32,
    seen_output: String,
    /// The microphone's mute as last seen, for its pop-up (None: not read yet).
    seen_mic: Option<bool>,
    /// The Bluetooth devices as last seen, for their pop-ups (None: not read yet).
    seen_devices: Option<Vec<(String, u8)>>,
    /// The colour app last warned about Night light (empty once it leaves the front).
    night_warned: String,
    /// When another app started using the mic (a call), and the download being shown.
    call_since: Option<Instant>,
    seen_download: Option<String>,

    inbox_tx: Sender<Inbox>,
    /// The local notify endpoint: None until started, then Ok or why it couldn't.
    hook: Option<Result<(), String>>,
    inbox_rx: Receiver<Inbox>,
    /// The Web tab's address field while adding a site.
    web_adding: Option<String>,
    /// The Widgets tab shows reminders instead of its tiles; the draft title.
    reminders_open: bool,
    reminder_draft: String,
    events: Receiver<tray::Event>,
    tray: Option<tray::Tray>,

    watch: Arc<Watch>,
    open: bool,
    /// Testing: BRIM_OPEN=<tab> opens the card on that tab at start and keeps it open.
    pinned_open: bool,
    /// A Widgets tile being dragged out of the card, toward the desktop.
    tile_drag: Option<tabs::tiles::Widget>,
    opened_by_key: bool,
    hover_since: Option<Instant>,
    left_at: Option<Instant>,
    anim: island::Anim,
    /// The zoom includes Open size: from the moment the card starts to open until
    /// it is back to a resting pill.
    big: bool,
    /// Card height of the tab last shown, for fading while it closes.
    card_h: f32,
    tab: Tab,

    hwnd: Option<windows::Win32::Foundation::HWND>,
    region: Option<[i32; 6]>,
    hidden_from_capture: bool,
    placed: Option<[i32; 6]>,
    /// Brim's taskbar: its apps, when they were last read, the app in front,
    /// where the bar was put and the window holding its strip of the screen.
    bar_apps: Vec<bar::BarApp>,
    bar_checked: Option<Instant>,
    bar_front: Option<isize>,
    bar_screens: Vec<bar::BarScreen>,
    bar_launch: Option<(String, [i32; 4], Instant)>,
    /// Tray icons Windows shows on its taskbar (by window), the icons' last
    /// change seen, and the hidden icons' flyout (from where, when closed).
    bar_tray_shown: Vec<isize>,
    bar_tray_rev: u64,
    bar_tray_open: Option<egui::Pos2>,
    bar_tray_placed: bool,
    bar_tray_closed: Option<Instant>,
    bar_menu: Option<bar::BarMenu>,
    bar_menu_placed: bool,
    bar_preview: Option<bar_preview::Preview>,
    bar_preview_closed: Option<Instant>,
    bar_hover: Option<(String, Instant)>,
    start_opened: Option<Instant>,
    last_frame: Option<Instant>,
    start_open: bool,
    start_focused: bool,
    start_placed: bool,
    start_closed: Option<Instant>,
    start_query: String,
    start_apps: Vec<(String, String)>,
    start_load: Option<std::sync::mpsc::Receiver<Vec<(String, String)>>>,
    /// Windows' taskbar as last set: (hidden, auto-hiding).
    taskbar_applied: Option<(bool, bool)>,
    /// Every screen: the screen the resting island went to last.
    every_at: Option<[i32; 4]>,
    /// Every screen: where each other screen's resting island was put, by screen.
    twin_placed: std::collections::HashMap<[i32; 4], [i32; 4]>,
    /// Window origin on screen, in points.
    origin: egui::Pos2,

    settings_open: bool,
    settings_page: settings_win::Page,
    settings_query: String,
    city_query: String,
    city_typed_at: Option<Instant>,
    autostart: bool,
    geist: bool,
    quit: bool,
}

impl Brim {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let store = Store::load();
        i18n::set(&store.settings.language);
        let geist = install_fonts(ctx, &store.settings.font);
        style(ctx);

        let media = Arc::new(Mutex::new(MediaState::default()));
        let (media_tx, rx) = channel();
        media::spawn(media.clone(), rx, ctx.clone());

        let notify: Arc<Mutex<NotifyState>> = Default::default();
        let notify_on = Arc::new(AtomicBool::new(store.settings.notifications));
        let (notify_tx, rx) = channel();
        notify::spawn(notify.clone(), notify_on.clone(), rx, ctx.clone());

        let weather: Arc<Mutex<WeatherState>> = Default::default();
        let (weather_tx, rx) = channel();
        weather::spawn(weather.clone(), rx, ctx.clone());
        if let Some(p) = &store.settings.weather_place {
            let _ = weather_tx.send(WeatherCmd::Refresh(p.clone(), store.settings.fahrenheit));
        }

        let stats_state: Arc<Mutex<stats::Stats>> = Default::default();
        let want_stats = Arc::new(AtomicBool::new(false));
        let (obs, obs_target): (Arc<Mutex<obs::Obs>>, Arc<Mutex<obs::Target>>) = Default::default();
        let (obs_tx, obs_rx) = channel();
        obs::spawn(obs.clone(), obs_target.clone(), obs_rx, ctx.clone());
        stats::spawn(stats_state.clone(), want_stats.clone(), ctx.clone());

        let watch: Arc<Watch> = Default::default();
        watch_cursor(watch.clone(), ctx.clone());

        let (inbox_tx, inbox_rx) = channel();
        // Listen from launch, not from the first painted frame (none come while the screen sleeps).
        let hook = (store.settings.notify_endpoint || store.settings.agents_on)
            .then(|| hook::start(store.settings.notify_port, inbox_tx.clone(), ctx.clone()));
        // The phone remote, if it was on; a failure shows in the Phone tab.
        let (deck, deck_error) = if store.settings.deck_on {
            let ids = store
                .settings
                .deck_phones
                .iter()
                .map(|p| p.id.clone())
                .collect();
            match deck::start(ids, ctx.clone()) {
                Ok(d) => (Some(d), None),
                Err(e) => (None, Some(e)),
            }
        } else {
            (None, None)
        };
        let (event_tx, events) = channel();
        let tray = tray::Tray::start(event_tx, ctx.clone(), &store.settings.hotkeys);

        let tab = store.settings.last_tab;
        let focus_total = Duration::from_secs(store.settings.focus_minutes as u64 * 60);
        Self {
            images: Images::new(ctx),
            backdrop: backdrop::Backdrop::start(ctx.clone()),
            backdrop_tex: None,
            backdrop_lum: 0.0,
            lyrics: Default::default(),
            lyrics_open: false,
            media,
            media_tx,
            art_version: u64::MAX,
            art: None,
            art_glow: None,
            paused_since: None,
            notify,
            notify_on,
            notify_tx,
            pop: None,
            weather,
            weather_tx,
            audio: audio::Audio::start(ctx.clone()),
            hw: hw::Hw::start(ctx.clone()),
            stats: stats_state,
            want_stats,
            chat: Default::default(),
            agents: Vec::new(),
            claude_hooked: None,
            obs,
            obs_target,
            obs_tx,
            obs_checked: None,
            clipboard: arboard::Clipboard::new().ok(),
            clip_seq: sys::clipboard_sequence(),
            clip_filter: ClipFilter::All,
            clip_scroll: 0.0,
            copied: None,
            snippet_draft: None,
            key_recording: None,
            todo_draft: None,
            calc: String::new(),
            record_turn: 0.0,
            note_editing: false,
            note_focused: false,
            photos: Default::default(),
            desk_shapes: Default::default(),
            windows_animates: sys::windows_animates(),
            chimes: None,
            snippet_copied: None,
            trimmed_at: Instant::now(),
            shelf_selected: None,
            shelf_scroll: 0.0,
            share: None,
            share_error: None,
            share_downloads: 0,
            deck,
            deck_error,
            wall: None,
            fps: None,
            fps_asked: false,
            switcher: None,
            camera: None,
            camera_frame: 0,
            mic_test_until: None,
            recording: None,
            focus: Focus {
                phase: FocusPhase::Idle,
                ends: None,
                paused: None,
                total: focus_total,
            },
            hud: None,
            seen_volume_change: None,
            lock_keys: sys::lock_keys(),
            seen_brightness: 0,
            seen_battery: 0,
            seen_output: String::new(),
            seen_mic: None,
            seen_devices: None,
            night_warned: String::new(),
            call_since: None,
            seen_download: None,
            inbox_tx,
            hook,
            inbox_rx,
            web_adding: None,
            reminders_open: false,
            reminder_draft: String::new(),
            events,
            tray,
            watch,
            open: false,
            pinned_open: false,
            tile_drag: None,
            opened_by_key: false,
            hover_since: None,
            left_at: None,
            anim: island::Anim::default(),
            big: false,
            card_h: tab.height(),
            tab,
            hwnd: None,
            region: None,
            hidden_from_capture: false,
            placed: None,
            taskbar_applied: None,
            bar_apps: Vec::new(),
            bar_checked: None,
            bar_front: None,
            bar_screens: Vec::new(),
            bar_launch: None,
            bar_tray_shown: Vec::new(),
            bar_tray_rev: u64::MAX,
            bar_tray_open: None,
            bar_tray_placed: false,
            bar_tray_closed: None,
            bar_menu: None,
            bar_menu_placed: false,
            bar_preview: None,
            bar_preview_closed: None,
            bar_hover: None,
            start_opened: None,
            last_frame: None,
            start_open: false, // BRIM_START=1 opens it (for screenshots), once the list is read
            start_focused: false,
            start_placed: false,
            start_closed: None,
            start_query: String::new(),
            start_apps: Vec::new(),
            start_load: std::env::var("BRIM_START").is_ok().then(|| {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || tx.send(sys::all_apps()));
                rx
            }),
            every_at: None,
            twin_placed: Default::default(),
            origin: egui::Pos2::ZERO,
            // For screenshots in testing: BRIM_SETTINGS=appearance opens Settings on that page.
            settings_open: std::env::var("BRIM_SETTINGS").is_ok(),
            settings_page: std::env::var("BRIM_SETTINGS")
                .ok()
                .and_then(|v| settings_win::Page::named(&v))
                .unwrap_or(settings_win::Page::General),
            settings_query: String::new(),
            city_query: String::new(),
            city_typed_at: None,
            autostart: sys::autostart_enabled(),
            geist,
            quit: false,
            store,
        }
    }

    /// The island's colours. Over a bright backdrop, see-through surfaces
    /// switch to dark ink.
    fn pal(&self) -> theme::Palette {
        let p = self.window_pal();
        if p.glass && self.backdrop_tex.is_some() && self.backdrop_lum > theme::BRIGHT {
            p.over_bright()
        } else {
            p
        }
    }

    /// How much bigger the open card is than the pill. 1 while Settings is open:
    /// the zoom is shared, and the settings window shouldn't grow with the card.
    pub(crate) fn open_scale(&self) -> f32 {
        if self.settings_open {
            1.0
        } else {
            self.store.settings.open_size.clamp(0.8, 1.5)
        }
    }

    /// The settings window keeps the solid surface's colours.
    fn window_pal(&self) -> theme::Palette {
        let p = theme::Palette::new(self.store.settings.surface, self.store.settings.accent);
        if self.store.settings.high_contrast || sys::high_contrast() {
            p.brighter_text()
        } else {
            p
        }
    }

    // ---------- events from the tray, hotkeys and worker threads ----------

    fn handle_events(&mut self, ctx: &egui::Context) {
        while let Ok(e) = self.events.try_recv() {
            match e {
                tray::Event::ToggleCard => self.toggle_card(),
                tray::Event::PlayPause => {
                    let _ = self.media_tx.send(MediaCmd::Toggle);
                }
                tray::Event::ToggleHidden => {
                    self.store.settings.hidden = !self.store.settings.hidden;
                    self.store.save();
                }
                tray::Event::MicMute => {
                    let muted = self.audio.snapshot().mic_muted;
                    self.audio.send(audio::AudioCmd::SetMicMute(!muted));
                    self.show_hud(Hud::Message(
                        if muted {
                            icons::Icon::Mic
                        } else {
                            icons::Icon::MicOff
                        },
                        if muted { "Mic on" } else { "Mic muted" }.into(),
                    ));
                }
                tray::Event::Screenshot => self.take_screenshot(),
                tray::Event::Record => self.toggle_recording(),
                tray::Event::PickColor => {
                    let hud = match sys::pixel_under_cursor() {
                        Some([r, g, b]) => {
                            let hex = format!("#{r:02X}{g:02X}{b:02X}");
                            if let Some(c) = self.clipboard.as_mut() {
                                let _ = c.set_text(hex.clone());
                            }
                            Hud::Message(
                                icons::Icon::Palette,
                                crate::i18n::trf("{} copied", &[&(hex)]),
                            )
                        }
                        None => {
                            Hud::Message(icons::Icon::Palette, "Couldn't read the screen".into())
                        }
                    };
                    self.show_hud(hud);
                }
                tray::Event::FocusTimer => self.toggle_focus(),
                tray::Event::NextOutput => self.audio.send(audio::AudioCmd::NextOutput),
                tray::Event::PowerMode => {
                    let cur = self.hw.state.lock().unwrap().power_mode;
                    let all = hw::PowerMode::ALL;
                    let next = all[cur
                        .and_then(|c| all.iter().position(|m| *m == c))
                        .map_or(1, |i| (i + 1) % all.len())];
                    self.hw.state.lock().unwrap().power_mode = Some(next);
                    self.hw.send(hw::HwCmd::PowerMode(next));
                    self.show_hud(Hud::Message(
                        icons::Icon::Battery,
                        crate::i18n::trf("Power mode: {}", &[&crate::i18n::tr(next.label())]),
                    ));
                }
                tray::Event::NewReminder => {
                    self.open_card();
                    self.opened_by_key = true;
                    self.tab = Tab::Widgets;
                    self.reminders_open = true;
                }
                tray::Event::Slot(i) => {
                    if let Some(Some(path)) = self.store.settings.launcher.get(i as usize) {
                        sys::open(&path.clone());
                    }
                }
                tray::Event::ObsRecord => {
                    let _ = self.obs_tx.send(obs::ObsCmd::ToggleRecord);
                }
                tray::Event::ObsStream => {
                    let _ = self.obs_tx.send(obs::ObsCmd::ToggleStream);
                }
                tray::Event::Settings => self.settings_open = true,
                tray::Event::Quit => self.quit = true,
            }
        }
        if let Some(t) = &self.tray {
            t.set_hidden(self.store.settings.hidden);
        }
        while let Ok(msg) = self.inbox_rx.try_recv() {
            match msg {
                Inbox::ShelfFiles(files) => {
                    for f in files {
                        self.store.add_to_shelf(f);
                    }
                    self.shelf_selected = None;
                    self.store.save();
                }
                Inbox::WebExtension(folder) => {
                    if !self.store.settings.web_extensions.contains(&folder) {
                        self.store.settings.web_extensions.push(folder);
                        self.store.save();
                    }
                }
                Inbox::WallpaperVideo(path) => {
                    self.store.settings.wallpaper_video = path;
                    self.store.settings.wallpaper_on = true;
                    self.store.save();
                }
                Inbox::LauncherSlot(i, path) => {
                    if let Some(slot) = self.store.settings.launcher.get_mut(i) {
                        *slot = Some(path);
                        self.store.save();
                    }
                }
                Inbox::Screenshot(Ok(path)) => {
                    let p = path.display().to_string();
                    self.store.add_to_shelf(p.clone());
                    self.log(LogItem {
                        kind: LogKind::Screenshot,
                        app: "Brim".into(),
                        title: crate::i18n::tr("Screenshot saved").into(),
                        body: file_name(&p),
                        open: Some(p),
                        ..Default::default()
                    });
                }
                Inbox::Screenshot(Err(e)) => self.show_hud(Hud::Message(icons::Icon::Camera, e)),
                Inbox::SiteIcon(host) => self.images.forget(&format!("site:{host}")),
                Inbox::MediaInfo(text) => self.show_hud(Hud::Message(icons::Icon::Image, text)),
                Inbox::Notice(item) => {
                    if self.store.settings.notify_endpoint {
                        self.log(item);
                    }
                }
                Inbox::Agent(ev) if self.store.settings.agents_on => {
                    let name = if ev.project.is_empty() {
                        ev.agent.clone()
                    } else {
                        ev.project.clone()
                    };
                    let title = match agents::apply(&mut self.agents, &ev) {
                        agents::News::NeedsYou(msg) => {
                            Some((crate::i18n::trf("{} needs you", &[&(name)]), msg))
                        }
                        agents::News::Finished if self.store.settings.agents_finished => {
                            Some((crate::i18n::trf("{} is done", &[&(name)]), String::new()))
                        }
                        _ => None,
                    };
                    if let Some((title, body)) = title {
                        self.log(store::LogItem {
                            kind: store::LogKind::Notification,
                            app: ev.agent,
                            title,
                            body,
                            ..Default::default()
                        });
                    }
                }
                Inbox::Agent(_) => {}
                Inbox::ClipImage(clip) => {
                    self.store.clips.retain(|c| c.image != clip.image);
                    self.store.push_clip(clip);
                    self.store.save();
                }
            }
        }
        if self.quit {
            if let Some(rec) = self.recording.take() {
                let _ = rec.stop();
            }
            self.store.save();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Add to the island log and pop it on the closed island.
    fn log(&mut self, item: LogItem) {
        let item = LogItem {
            at: if item.at == 0 {
                store::now_secs()
            } else {
                item.at
            },
            ..item
        };
        if self.store.settings.notification_pop && !self.open {
            self.pop = Some((item.clone(), Instant::now()));
        }
        self.store.add_log(item);
        self.store.save();
    }

    fn show_hud(&mut self, hud: Hud) {
        if !self.open {
            self.hud = Some((hud, Instant::now()));
        }
    }

    // ---------- background bookkeeping, every frame ----------

    /// Record whatever was just copied: files, text, or an image (saved as PNG on a worker).
    fn poll_clipboard(&mut self) {
        let seq = sys::clipboard_sequence();
        if seq == self.clip_seq {
            return;
        }
        self.clip_seq = seq;
        let Some(cb) = self.clipboard.as_mut() else {
            return;
        };
        if let Ok(files) = cb.get().file_list()
            && !files.is_empty()
        {
            self.store.push_clip(Clip::files(
                files.iter().map(|p| p.display().to_string()).collect(),
            ));
            self.store.save();
        } else if let Ok(text) = cb.get_text() {
            if !text.trim().is_empty() {
                self.store.push_clip(Clip::text(text));
                self.store.save();
            }
        } else if let Ok(img) = cb.get_image()
            && img.width * img.height <= 40_000_000
        {
            let (w, h, bytes) = (img.width as u32, img.height as u32, img.bytes.into_owned());
            let tx = self.inbox_tx.clone();
            std::thread::spawn(move || {
                use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
                let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one(&bytes);
                let name = format!("{hash:016x}.png");
                let dir = store::clips_dir();
                let _ = std::fs::create_dir_all(&dir);
                let path = dir.join(&name);
                if path.exists()
                    || image::save_buffer(&path, &bytes, w, h, image::ColorType::Rgba8).is_ok()
                {
                    let _ = tx.send(Inbox::ClipImage(Clip {
                        image: Some(name),
                        width: w,
                        height: h,
                        at: store::now_secs(),
                        ..Default::default()
                    }));
                }
            });
        }
    }

    fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().display().to_string())
                .filter(|p| !p.is_empty())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        // A single photo or video: say what it is (read off the UI thread).
        if self.store.settings.media_info_on_drop
            && let [one] = dropped.as_slice()
        {
            let (tx, path, ctx) = (self.inbox_tx.clone(), one.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Some(text) = sys::media_info(&path) {
                    let _ = tx.send(Inbox::MediaInfo(text));
                    ctx.request_repaint();
                }
            });
        }
        for p in dropped.into_iter().rev() {
            self.store.add_to_shelf(p);
        }
        self.store.save();
        self.tab = Tab::Files;
        self.shelf_selected = None;
    }

    fn check_notifications(&mut self) {
        let fresh = self.notify.lock().unwrap().fresh.take();
        if let Some(n) = fresh {
            self.log(LogItem {
                kind: LogKind::Notification,
                app: n.app.clone(),
                aumid: n.aumid.clone(),
                title: n.title.clone(),
                body: n.body.clone(),
                at: n.at,
                open: (!n.aumid.is_empty()).then(|| sys::app_icon_path(&n.aumid)),
                note_id: Some(n.id),
            });
        }
        let secs = self.store.settings.notification_seconds.max(1) as u64
            * if self.store.settings.keep_notices_longer {
                2
            } else {
                1
            };
        if !self.reminder_pop()
            && self
                .pop
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(secs))
        {
            self.pop = None;
        }
    }

    /// Night light warms the screen, which misleads colour work: say so once each
    /// time a photo or video editor comes to the front while it is on.
    fn check_night_light(&mut self) {
        const COLOUR_APPS: [&str; 12] = [
            "photoshop",
            "lightroom",
            "premiere",
            "afterfx",
            "resolve",
            "captureone",
            "affinity",
            "gimp",
            "krita",
            "blender",
            "illustrator",
            "darktable",
        ];
        if !self.store.settings.night_light_warning {
            return;
        }
        let app = sys::foreground_app().unwrap_or_default();
        let colour = COLOUR_APPS
            .iter()
            .any(|c| app.to_ascii_lowercase().replace(' ', "").contains(c));
        if !colour {
            self.night_warned.clear();
            return;
        }
        let on = self.hw.state.lock().unwrap().night_light == Some(true);
        if on && self.night_warned != app {
            self.night_warned = app.clone();
            self.log(LogItem {
                kind: LogKind::Notification,
                app: NIGHT_LIGHT_APP.into(),
                title: crate::i18n::trf(
                    "Night light is on: colours in {} look warmer than they are",
                    &[&(app)],
                ),
                ..Default::default()
            });
        }
    }

    fn check_huds(&mut self) {
        let (volume_hud, lock_hud) = (self.store.settings.volume_hud, self.store.settings.lock_hud);
        audio::hide_volume_popup(self.store.settings.hide_volume_popup);
        let changed = self.audio.state.lock().unwrap().changed_at;
        if changed != self.seen_volume_change {
            self.seen_volume_change = changed;
            if volume_hud && changed.is_some() {
                self.show_hud(Hud::Volume);
            }
        }
        let w = &self.watch;
        let keys = (
            w.caps.load(Ordering::Relaxed),
            w.num.load(Ordering::Relaxed),
            w.scroll.load(Ordering::Relaxed),
        );
        if keys != self.lock_keys {
            if keys.0 != self.lock_keys.0 && lock_hud {
                self.show_hud(Hud::Lock("Caps Lock", keys.0));
            } else if keys.1 != self.lock_keys.1 && lock_hud {
                self.show_hud(Hud::Lock("Num Lock", keys.1));
            } else if keys.2 != self.lock_keys.2 && lock_hud {
                self.show_hud(Hud::Lock("Scroll Lock", keys.2));
            }
            self.lock_keys = keys;
        }
        let system_hud = self.store.settings.system_hud;
        // Each starts from 0 ("not read yet"), so the first reading never pops up.
        let b = self.watch.brightness.load(Ordering::Relaxed);
        if b != self.seen_brightness {
            if self.seen_brightness != 0 && b != 0 && system_hud {
                self.show_hud(Hud::Brightness);
            }
            self.seen_brightness = b;
        }
        let bat = self.watch.battery.load(Ordering::Relaxed);
        if bat != self.seen_battery {
            if let Some(hud) = battery_news(self.seen_battery, bat)
                && system_hud
            {
                self.show_hud(hud);
            }
            self.seen_battery = bat;
        }
        let (mic_muted, has_mic) = {
            let a = self.audio.state.lock().unwrap();
            (a.mic_muted, a.has_mic)
        };
        if has_mic && self.seen_mic != Some(mic_muted) {
            if self.seen_mic.is_some() && system_hud {
                self.show_hud(Hud::Message(
                    if mic_muted {
                        icons::Icon::MicOff
                    } else {
                        icons::Icon::Mic
                    },
                    if mic_muted { "Mic muted" } else { "Mic on" }.into(),
                ));
            }
            self.seen_mic = Some(mic_muted);
        }
        self.check_night_light();
        let devices = self.watch.devices.lock().unwrap().clone();
        if let Some(now) = devices
            && self.seen_devices.as_ref() != Some(&now)
        {
            if let Some(before) = &self.seen_devices
                && self.store.settings.bluetooth_hud
            {
                let news = now
                    .iter()
                    .find(|d| !before.iter().any(|b| b.0 == d.0))
                    .map(|(n, pct)| crate::i18n::trf("{} connected · {}%", &[&(n), &(pct)]))
                    .or_else(|| {
                        before
                            .iter()
                            .find(|b| !now.iter().any(|d| d.0 == b.0))
                            .map(|(n, _)| crate::i18n::trf("{} disconnected", &[&(n)]))
                    });
                if let Some(text) = news {
                    self.show_hud(Hud::Message(icons::Icon::Bluetooth, text));
                }
            }
            self.seen_devices = Some(now);
        }
        let out = self.audio.state.lock().unwrap().out_name.clone();
        if out != self.seen_output {
            if !self.seen_output.is_empty() && !out.is_empty() && system_hud {
                self.show_hud(Hud::Message(icons::Icon::Headphones, out.clone()));
            }
            self.seen_output = out;
        }

        // Live activities: a call while another app has the mic, and downloads.
        let mic = self.watch.mic_busy.load(Ordering::Relaxed);
        if mic != self.call_since.is_some() {
            self.call_since = mic.then(Instant::now);
        }
        let download = self
            .watch
            .download
            .lock()
            .unwrap()
            .as_ref()
            .map(|d| d.0.clone());
        if download != self.seen_download {
            if let Some(done) = self.seen_download.take()
                && download.is_none()
                && self.store.settings.download_activity
            {
                if sys::downloads_dir().join(&done).exists() {
                    self.show_hud(Hud::Message(
                        icons::Icon::Download,
                        crate::i18n::trf("Downloaded {}", &[&(done)]),
                    ));
                } else if sys::export_dirs().iter().any(|d| d.join(&done).exists()) {
                    self.show_hud(Hud::Message(
                        icons::Icon::Download,
                        crate::i18n::trf("Finished {}", &[&(done)]),
                    ));
                }
            }
            self.seen_download = download;
        }
        if self.hud.as_ref().is_some_and(|(_, at)| {
            at.elapsed()
                > Duration::from_millis(if self.store.settings.keep_notices_longer {
                    3200
                } else {
                    1600
                })
        }) {
            self.hud = None;
        }
    }

    fn tick_focus(&mut self) {
        if !self.focus.running() || self.focus.left() > Duration::ZERO {
            return;
        }
        let s = &self.store.settings;
        let (title, next, mins) = match self.focus.phase {
            FocusPhase::Focus => (
                crate::i18n::tr("Focus session done"),
                FocusPhase::Break,
                s.break_minutes,
            ),
            _ => (
                crate::i18n::tr("Break's over"),
                FocusPhase::Idle,
                s.focus_minutes,
            ),
        };
        self.focus.phase = next;
        self.focus.total = Duration::from_secs(mins as u64 * 60);
        self.focus.ends = (next != FocusPhase::Idle).then(|| Instant::now() + self.focus.total);
        self.focus.paused = None;
        let body = if next == FocusPhase::Break {
            crate::i18n::trf("{} minute break", &[&(mins)])
        } else {
            crate::i18n::tr("Ready for another round").into()
        };
        self.log(LogItem {
            kind: LogKind::Focus,
            app: crate::i18n::tr("Focus timer").into(),
            title: title.into(),
            body,
            ..Default::default()
        });
    }

    fn tick_reminders(&mut self) {
        let now = store::now_secs();
        while self.store.reminders.first().is_some_and(|r| r.due <= now) {
            let r = self.store.reminders.remove(0);
            self.store.save();
            self.log(LogItem {
                kind: LogKind::Reminder,
                app: crate::i18n::tr("Reminder").into(),
                title: r.title,
                ..Default::default()
            });
        }
        // The chime: once when it goes off, then (until answered) every 15 s for a minute.
        if !self.reminder_pop() {
            self.chimes = None;
            return;
        }
        use store::ReminderSound;
        let sound = self.store.settings.reminder_sound;
        match self.chimes {
            None if sound != ReminderSound::Off => {
                sys::chime();
                self.chimes = Some((Instant::now(), Instant::now()));
            }
            Some((first, last))
                if sound == ReminderSound::UntilAnswered
                    && last.elapsed() >= Duration::from_secs(15)
                    && first.elapsed() < Duration::from_secs(60) =>
            {
                sys::chime();
                self.chimes = Some((first, Instant::now()));
            }
            _ => {}
        }
    }

    /// Add a reminder from typed text ("20m milk", "19:30 call mum").
    pub(crate) fn add_reminder(&mut self, text: &str) -> bool {
        let t = sys::local_time();
        let now = reminder::Now {
            minute_of_day: t.wHour as u32 * 60 + t.wMinute as u32,
            secs: store::now_secs(),
        };
        let Some((title, due)) = reminder::parse(text, &now) else {
            return false;
        };
        self.store.reminders.push(store::Reminder {
            title,
            due,
            set_at: now.secs,
        });
        self.store.reminders.sort_by_key(|r| r.due);
        self.store.save();
        true
    }

    fn update_art(&mut self, ctx: &egui::Context) {
        let m = self.media.lock().unwrap();
        if m.art_version == self.art_version {
            return;
        }
        self.art_version = m.art_version;
        match &m.art {
            Some(img) => {
                self.art = Some(ctx.load_texture(
                    "media-art",
                    (**img).clone(),
                    egui::TextureOptions::LINEAR,
                ));
                self.art_glow = Some(ctx.load_texture(
                    "media-glow",
                    glow_image(img),
                    egui::TextureOptions::LINEAR,
                ));
            }
            None => {
                self.art = None;
                self.art_glow = None;
            }
        }
    }

    // ---------- actions shared by tabs, hotkeys and the tray ----------

    fn take_screenshot(&mut self) {
        let was_open = self.open;
        self.close();
        let tx = self.inbox_tx.clone();
        std::thread::spawn(move || {
            // Let the card shrink out of the picture first.
            std::thread::sleep(Duration::from_millis(if was_open { 450 } else { 60 }));
            let _ = tx.send(Inbox::Screenshot(sys::screenshot()));
        });
    }

    fn toggle_recording(&mut self) {
        if let Some(rec) = self.recording.take() {
            match rec.stop() {
                Ok(path) => {
                    let p = path.display().to_string();
                    self.log(LogItem {
                        kind: LogKind::Recording,
                        app: "Brim".into(),
                        title: crate::i18n::tr("Recording saved").into(),
                        body: file_name(&p),
                        open: Some(p),
                        ..Default::default()
                    });
                }
                Err(e) => self.show_hud(Hud::Message(icons::Icon::Record, e)),
            }
        } else {
            let s = &self.store.settings;
            match recorder::start(s.record_mic, s.record_pc_sound) {
                Ok(r) => {
                    self.recording = Some(r);
                    self.close();
                }
                Err(e) => self.show_hud(Hud::Message(icons::Icon::Record, e)),
            }
        }
    }

    fn open_log_item(&mut self, item: &LogItem) {
        if let Some(target) = &item.open {
            sys::open(target);
        }
    }
}

impl eframe::App for Brim {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // fully transparent outside the island
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(rec) = self.recording.take() {
            let _ = rec.stop();
        }
        self.bar_release();
        taskbar::apply(false, false, &mut self.store.settings.taskbar_autohide_was);
        self.store.save();
        hw::restore_on_exit();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // One frame per screen refresh at most, however many windows are drawn.
        let frame = Duration::from_secs_f64(1.0 / sys::refresh_hz().clamp(30, 360) as f64);
        if let Some(e) = self.last_frame.map(|t| t.elapsed())
            && e < frame
        {
            std::thread::sleep(frame - e);
        }
        self.last_frame = Some(Instant::now());
        if !self.pinned_open
            && let Ok(tab) = std::env::var("BRIM_OPEN")
        {
            self.open_card();
            if let Some(t) = Tab::ALL
                .into_iter()
                .find(|t| format!("{t:?}").eq_ignore_ascii_case(&tab))
            {
                self.tab = t;
            }
            self.pinned_open = true;
        }
        // Open size changes the zoom only while the pill rests, where the island
        // layer's transform hides the switch (see `island::open_transform`).
        if self.open {
            self.big = true;
        } else if self.anim.settled() {
            self.big = false;
        }
        let grow = if self.big { self.open_scale() } else { 1.0 };
        let zoom = self.store.settings.size.clamp(0.8, 1.5) * grow;
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
        }
        sys::TIME_FORMAT.store(self.store.settings.time_format, Ordering::Relaxed);
        // Where OBS is: its own settings (re-read now and then) or what was typed.
        if self
            .obs_checked
            .is_none_or(|t| t.elapsed() > Duration::from_secs(5))
        {
            self.obs_checked = Some(Instant::now());
            let s = &self.store.settings;
            let target = match (s.obs_on, s.obs_auto) {
                (false, _) => None,
                (true, true) => obs::from_obs_config(),
                (true, false) => Some((s.obs_port, s.obs_password.clone())),
            };
            let mut t = self.obs_target.lock().unwrap();
            if *t != target {
                *t = target;
            }
        }
        {
            // Follow the Twitch channel set in Settings; a new one starts a new reader.
            let want = self.store.settings.twitch_channel.trim().to_string();
            let mut c = self.chat.lock().unwrap();
            if c.channel != want {
                c.channel = want.clone();
                c.recent.clear();
                c.error = None;
                drop(c);
                if !want.is_empty() {
                    chat::follow(self.chat.clone(), want, ctx.clone());
                }
            }
        }
        if (self.store.settings.notify_endpoint || self.store.settings.agents_on)
            && self.hook.is_none()
        {
            self.hook = Some(hook::start(
                self.store.settings.notify_port,
                self.inbox_tx.clone(),
                ctx.clone(),
            ));
        }
        stats::IN_BITS.store(self.store.settings.net_bits, Ordering::Relaxed);
        {
            let s = &self.store.settings;
            if *sys::EXPORT_DIRS.lock().unwrap() != s.export_dirs {
                *sys::EXPORT_DIRS.lock().unwrap() = s.export_dirs.clone();
            }
            if *sys::SENSOR_IGNORE.lock().unwrap() != s.sensor_ignore {
                *sys::SENSOR_IGNORE.lock().unwrap() = s.sensor_ignore.clone();
            }
            let mut f = media::FILTER.lock().unwrap();
            if f.0 != s.music_from || f.1 != s.music_apps {
                *f = (s.music_from, s.music_apps.clone());
            }
        }
        self.handle_events(&ctx);
        self.poll_clipboard();
        self.take_dropped_files(&ctx);
        self.check_notifications();
        self.check_huds();
        self.tick_focus();
        self.tick_reminders();
        self.update_art(&ctx);
        let s = &self.store.settings;
        let want_fps = s.gamer_overlay && s.overlay_show.iter().any(|k| k == "fps");
        if want_fps != self.fps.is_some() {
            self.fps = want_fps.then(fps::Fps::start);
        }
        if let Some(d) = &self.deck {
            let apps = self.deck_apps();
            let mut ph = d.phones.lock().unwrap();
            if ph.apps != apps {
                ph.apps = apps;
            }
        }
        let located = self.weather.lock().unwrap().located.take();
        if let Some(place) = located {
            self.set_place(place);
        }
        if self.trimmed_at.elapsed() > Duration::from_secs(60) {
            self.trimmed_at = Instant::now();
            if self.store.trim_clips(store::now_secs()) {
                self.store.save();
            }
        }
        if let Some(share) = &self.share {
            let n = share.downloads.load(Ordering::Relaxed);
            if n > self.share_downloads {
                self.share_downloads = n;
                let name = share.file_name.clone();
                self.log(LogItem {
                    kind: LogKind::Phone,
                    app: crate::i18n::tr("Send to phone").into(),
                    title: crate::i18n::tr("Sent to your phone").into(),
                    body: name,
                    ..Default::default()
                });
            }
        }

        let s = &self.store.settings;
        // BRIM_KEEP_TASKBAR (testing): Brim's bar shows, Windows' taskbar stays.
        let keep = std::env::var("BRIM_KEEP_TASKBAR").is_ok();
        let want = (
            s.hide_taskbar || (s.brim_taskbar && !keep),
            s.taskbar_autohide_side && self.place() != store::Position::Top,
        );
        if self.taskbar_applied != Some(want) {
            let before = self.store.settings.taskbar_autohide_was;
            taskbar::apply(
                want.0,
                want.1,
                &mut self.store.settings.taskbar_autohide_was,
            );
            self.taskbar_applied = Some(want);
            if self.store.settings.taskbar_autohide_was != before {
                self.store.save();
            }
        }
        self.update_open(&ctx);
        // Price alerts keep the prices coming even while the Prices tile is hidden.
        if self.store.settings.tickers.contains(['>', '<']) {
            let symbols = probe::parse_symbols(&self.store.settings.tickers);
            let said = probe::with(5, &ctx, |pr| {
                pr.symbols = symbols;
                std::mem::take(&mut pr.alerts)
            });
            for text in said {
                self.show_hud(Hud::Message(icons::Icon::Bell, text));
            }
        }
        if self.store.settings.lyrics_in_pill || self.lyrics_open {
            let m = self.media.lock().unwrap().clone();
            if m.available {
                lyrics::want(&self.lyrics, &m.title, &m.artist, m.duration, &ctx);
            }
        }
        // The island has a layer of its own, so scaling it leaves the other windows be.
        let layer = egui::LayerId::new(egui::Order::Background, egui::Id::unique("brim-island"));
        let mut island_ui = ui.new_child(
            egui::UiBuilder::new()
                .layer_id(layer)
                .max_rect(ui.max_rect()),
        );
        self.island(&mut island_ui);
        self.island_twins(&ctx);
        self.desktop_layer(&ctx);
        self.taskbar_bar(&ctx);
        self.start_menu(&ctx);

        if self.lyrics_open {
            self.lyrics_window(&ctx);
        }
        self.alt_tab(&ctx);
        if self.settings_open {
            self.settings_window(&ctx);
        }

        // Keep timers, the clock and the clipboard fresh without spinning the CPU.
        ctx.request_repaint_after(Duration::from_millis(if self.open { 250 } else { 500 }));
    }
}

/// Watch the cursor and a few system states on a background thread, waking
/// the UI only when something it cares about changes.
fn watch_cursor(w: Arc<Watch>, ctx: egui::Context) {
    // Bluetooth batteries: a full device scan (~70 ms), so on its own thread.
    {
        let (w, ctx) = (w.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                let now = sys::device_batteries();
                let mut cur = w.devices.lock().unwrap();
                if cur.as_ref() != Some(&now) {
                    *cur = Some(now);
                    ctx.request_repaint();
                }
                drop(cur);
                std::thread::sleep(Duration::from_secs(10));
            }
        });
    }
    std::thread::spawn(move || {
        let mut tick = 0u32;
        let mut screen_was = 0isize;
        loop {
            std::thread::sleep(Duration::from_millis(30));
            tick += 1;
            // Every screen: the resting island follows the pointer to another screen.
            if let Some((x, y)) = sys::cursor_pos() {
                let m = sys::monitor_at(x, y);
                if m != screen_was {
                    screen_was = m;
                    ctx.request_repaint();
                }
            }
            let zone = *w.zone.lock().unwrap();
            if let (Some((x, y)), Some(zone)) = (sys::cursor_pos(), zone) {
                let inside = zone.contains(egui::pos2(x as f32, y as f32));
                if w.inside.swap(inside, Ordering::Relaxed) != inside {
                    ctx.request_repaint();
                }
            }
            let mut changed = false;
            let flip = |a: &AtomicBool, v: bool| a.swap(v, Ordering::Relaxed) != v;
            if tick.is_multiple_of(3) {
                let (caps, num, scroll) = sys::lock_keys();
                changed |= flip(&w.caps, caps);
                changed |= flip(&w.num, num);
                changed |= flip(&w.scroll, scroll);
            }
            if tick.is_multiple_of(8) {
                let b = sys::plan_brightness().map_or(0, |b| b + 1);
                changed |= w.brightness.swap(b, Ordering::Relaxed) != b;
            }
            if tick.is_multiple_of(16) {
                let b = hw::battery();
                let packed = if b.present {
                    b.percent as u32 | (b.charging as u32) << 8 | 1 << 9
                } else {
                    1 << 10
                };
                changed |= w.battery.swap(packed, Ordering::Relaxed) != packed;
            }
            if tick.is_multiple_of(33) {
                let (mic, cam) = sys::sensors_in_use();
                changed |= flip(&w.mic_busy, mic);
                changed |= flip(&w.cam_busy, cam);
                let d = sys::active_download().or_else(sys::active_export);
                let mut cur = w.download.lock().unwrap();
                if *cur != d {
                    *cur = d;
                    changed = true;
                }
            }
            if changed {
                ctx.request_repaint();
            }
            if tick.is_multiple_of(8) {
                let covered = sys::main_screen_covered();
                if w.covered.swap(covered, Ordering::Relaxed) != covered {
                    ctx.request_repaint();
                }
                let front = sys::foreground_app().unwrap_or_default();
                let mut cur = w.front.lock().unwrap();
                if *cur != front {
                    *cur = front;
                    ctx.request_repaint();
                }
                drop(cur);
                let game = sys::game_running();
                if w.game.swap(game, Ordering::Relaxed) != game {
                    ctx.request_repaint();
                }
                let full = sys::fullscreen_app();
                if w.fullscreen.swap(full, Ordering::Relaxed) != full {
                    ctx.request_repaint();
                }
            }
        }
    });
}

/// A battery pop-up worth showing between two readings (packed as the watcher
/// does): plugged in or out, or dropping to 20, 10 or 5 % on battery.
fn battery_news(old: u32, new: u32) -> Option<Hud> {
    let present = |v: u32| v & 1 << 9 != 0;
    if !present(old) || !present(new) {
        return None;
    }
    let (pct, charging) = ((new & 0xFF) as u8, new & 1 << 8 != 0);
    let (old_pct, was_charging) = ((old & 0xFF) as u8, old & 1 << 8 != 0);
    let low = !charging && [20, 10, 5].iter().any(|&l| old_pct > l && pct <= l);
    (charging != was_charging || low).then_some(Hud::Battery(pct, charging))
}

pub fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

/// A tiny, soft version of the album art: stretched over the music card it
/// gives the cover's colours as blurred streaks.
fn glow_image(img: &egui::ColorImage) -> egui::ColorImage {
    let [w, h] = img.resolution();
    let (gw, gh) = (8usize, 4usize);
    let mut out = vec![0u8; gw * gh * 4];
    let px = img.pixels();
    for gy in 0..gh {
        for gx in 0..gw {
            let (x0, x1) = (gx * w / gw, ((gx + 1) * w / gw).max(gx * w / gw + 1));
            let (y0, y1) = (gy * h / gh, ((gy + 1) * h / gh).max(gy * h / gh + 1));
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for y in (y0..y1.min(h)).step_by(2) {
                for x in (x0..x1.min(w)).step_by(2) {
                    let c = px[y * w + x];
                    r += c.r() as u32;
                    g += c.g() as u32;
                    b += c.b() as u32;
                    n += 1;
                }
            }
            let n = n.max(1);
            let i = (gy * gw + gx) * 4;
            out[i..i + 4].copy_from_slice(&[(r / n) as u8, (g / n) as u8, (b / n) as u8, 255]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([gw, gh], &out)
}

/// Fonts: Geist and Geist Mono when the person has put them in
/// %APPDATA%\Brim\fonts (and hasn't turned that off), otherwise Windows' own
/// Segoe UI and Cascadia Mono. Fallbacks cover symbols, emoji and CJK titles.
/// Returns whether Geist is in use.
/// The fonts Settings → Appearance offers; each is used when its files are in
/// %APPDATA%\Brim\fonts (Brim can't ship them), otherwise Segoe UI.
pub const FONTS: [&str; 6] = ["Geist", "Inter", "Roboto", "Noto Sans", "Manrope", "Nunito"];

/// Load `family` (one of FONTS, or "" for Segoe UI); true when its files were found.
fn install_fonts(ctx: &egui::Context, family: &str) -> bool {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut fonts = FontDefinitions::default();
    let user = store::data_dir().join("fonts");
    let win = Path::new("C:\\Windows\\Fonts");
    let read = |p: PathBuf| std::fs::read(p).ok();
    let find_user = |names: &[&str]| -> Option<Vec<u8>> {
        names.iter().find_map(|n| {
            ["ttf", "otf"]
                .iter()
                .find_map(|ext| read(user.join(format!("{n}.{ext}"))))
        })
    };
    // Files are named like Google Fonts' static ones: "NotoSans-SemiBold.ttf".
    let stem = family.replace(' ', "");
    let geist = if stem.is_empty() {
        None
    } else {
        let w = |weights: &[&str]| -> Option<Vec<u8>> {
            let names: Vec<String> = weights.iter().map(|x| format!("{stem}-{x}")).collect();
            find_user(&names.iter().map(String::as_str).collect::<Vec<_>>())
        };
        let regular = w(&["Regular"]);
        let mono = find_user(&[
            &format!("{stem}Mono-Regular"),
            &format!("{stem}Mono-Medium"),
        ])
        .or_else(|| read(win.join("CascadiaMono.ttf")))
        .or_else(|| read(win.join("consola.ttf")));
        // Regular is enough: missing weights fall back to the nearest one there.
        match (regular, mono) {
            (Some(r), Some(m)) => {
                let medium = w(&["Medium"]).unwrap_or_else(|| r.clone());
                let bold = w(&["Bold", "ExtraBold"]).unwrap_or_else(|| medium.clone());
                let semibold = w(&["SemiBold"]).unwrap_or_else(|| bold.clone());
                Some([r, medium, semibold, bold, m])
            }
            _ => None,
        }
    };
    let using_geist = geist.is_some();
    let [regular, medium, semibold, bold, mono] = geist.unwrap_or_else(|| {
        let get = |f: &str| read(win.join(f)).unwrap_or_default();
        let mono = read(win.join("CascadiaMono.ttf")).unwrap_or_else(|| get("consola.ttf"));
        [
            get("segoeui.ttf"),
            get("segoeui.ttf"),
            get("seguisb.ttf"),
            get("segoeuib.ttf"),
            mono,
        ]
    });
    let mut add = |name: &str, bytes: Vec<u8>| {
        if !bytes.is_empty() {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        }
    };
    add("b-regular", regular);
    add("b-medium", medium);
    add("b-semibold", semibold);
    add("b-bold", bold);
    add("b-mono", mono);
    let fallbacks = [
        "seguisym.ttf",
        "seguiemj.ttf",
        "msyh.ttc",
        "YuGothM.ttc",
        "malgun.ttf",
        "LeelawUI.ttf",
    ];
    for f in fallbacks {
        add(f, read(win.join(f)).unwrap_or_default());
    }
    let have = |n: &str| fonts.font_data.contains_key(n);
    let chain = |first: &str| -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        if have(first) {
            v.push(first.into());
        }
        v.extend(fallbacks.iter().filter(|f| have(f)).map(|f| f.to_string()));
        v
    };
    let mut set = |family: FontFamily, first: &str| {
        let mut list = chain(first);
        // Keep egui's built-in fonts last so something always renders.
        let rest: Vec<String> = fonts
            .families
            .get(&family)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !list.contains(n))
            .collect();
        list.extend(rest);
        fonts.families.insert(family, list);
    };
    set(FontFamily::Proportional, "b-regular");
    set(FontFamily::Monospace, "b-mono");
    for (fam, first) in [
        ("medium", "b-medium"),
        ("semibold", "b-semibold"),
        ("bold", "b-bold"),
    ] {
        let mut list = chain(first);
        let rest: Vec<String> = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !list.contains(n))
            .collect();
        list.extend(rest);
        fonts.families.insert(FontFamily::Name(fam.into()), list);
    }
    ctx.set_fonts(fonts);
    using_geist
}

fn style(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    let mut v = egui::Visuals::dark();
    v.panel_fill = egui::Color32::TRANSPARENT;
    v.window_fill = theme::hex(0x0B0B0C);
    v.extreme_bg_color = theme::hex(0x181819);
    v.selection.bg_fill = theme::hex(0xFFB7C5).gamma_multiply(0.4);
    v.widgets.inactive.corner_radius = 8.0.into();
    v.widgets.hovered.corner_radius = 8.0.into();
    v.widgets.active.corner_radius = 8.0.into();
    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(6.0, 4.0);
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 6.0;
    ctx.set_global_style(style);
}

fn main() -> eframe::Result {
    let icon = egui::IconData {
        rgba: logo::logo_rgba(64),
        width: 64,
        height: 64,
    };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Brim")
            .with_icon(Arc::new(icon))
            .with_inner_size(island::WIN)
            .with_position(egui::pos2(740.0, 0.0))
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Glow,
        // Each window waiting for the screen's refresh would make the island wait
        // once per window (bar, Start) each frame; `ui` paces frames instead.
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
        ..Default::default()
    };
    if Store::load().settings.draw_on_cpu {
        draw_on_cpu(&mut options);
    }
    eframe::run_native("Brim", options, Box::new(|cc| Ok(Box::new(Brim::new(cc)))))
}

/// Draw with Windows' software renderer (WARP, the "Basic Render Driver") through
/// Direct3D 12, presented through a composition visual so the window stays see-through.
fn draw_on_cpu(options: &mut eframe::NativeOptions) {
    use eframe::egui_wgpu::WgpuSetup;
    use eframe::wgpu;
    options.renderer = eframe::Renderer::Wgpu;
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        setup
            .instance_descriptor
            .backend_options
            .dx12
            .presentation_system = wgpu::wgt::Dx12SwapchainKind::DxgiFromVisual;
        setup.native_adapter_selector = Some(Arc::new(|adapters, _| {
            adapters
                .iter()
                .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
                .cloned()
                .ok_or_else(|| "Windows offers no software renderer".to_string())
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_pops_up_on_plug_and_low_levels() {
        let pack = |pct: u32, charging: bool| pct | (charging as u32) << 8 | 1 << 9;
        assert_eq!(
            battery_news(pack(50, false), pack(50, true)),
            Some(Hud::Battery(50, true))
        );
        assert_eq!(
            battery_news(pack(21, false), pack(20, false)),
            Some(Hud::Battery(20, false))
        );
        assert_eq!(battery_news(pack(20, false), pack(19, false)), None);
        assert_eq!(battery_news(pack(9, true), pack(10, true)), None);
        assert_eq!(battery_news(0, pack(50, true)), None); // first reading
    }
}
