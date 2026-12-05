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

mod audio;
mod camera;
mod hw;
mod icons;
mod images;
mod island;
mod logo;
mod media;
mod notify;
mod phone;
mod recorder;
mod settings_win;
mod stats;
mod store;
mod sys;
mod tabs;
mod theme;
mod tray;
mod ui;
mod weather;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, TextureHandle, Vec2};
use images::Images;
use media::{MediaCmd, MediaState};
use notify::{NotifyCmd, NotifyState};
use store::{Clip, LogItem, LogKind, Store, Tab};
use weather::{WeatherCmd, WeatherState};

/// Things finished off the UI thread, picked up on the next frame.
pub enum Inbox {
    ShelfFiles(Vec<String>),
    LauncherSlot(usize, String),
    Screenshot(Result<PathBuf, String>),
    ClipImage(Clip),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipFilter {
    All,
    Text,
    Links,
    Files,
    Images,
}

/// A short message in the resting pill (volume, lock keys, a saved file).
#[derive(Clone, PartialEq, Debug)]
pub enum Hud {
    Volume,
    Lock(&'static str, bool),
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
    pub caps: AtomicBool,
    pub num: AtomicBool,
}

pub struct Brim {
    store: Store,
    images: Images,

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

    clipboard: Option<arboard::Clipboard>,
    clip_seq: u32,
    clip_filter: ClipFilter,
    clip_scroll: f32,
    copied: Option<(usize, Instant)>,
    trimmed_at: Instant,

    shelf_selected: Option<usize>,
    shelf_scroll: f32,
    share: Option<phone::Share>,
    share_error: Option<String>,
    share_downloads: usize,

    camera: Option<camera::Camera>,
    camera_frame: u64,
    mic_test_until: Option<Instant>,

    recording: Option<recorder::Recording>,
    focus: Focus,
    hud: Option<(Hud, Instant)>,
    seen_volume_change: Option<Instant>,
    lock_keys: (bool, bool),

    inbox_tx: Sender<Inbox>,
    inbox_rx: Receiver<Inbox>,
    events: Receiver<tray::Event>,
    tray: Option<tray::Tray>,

    watch: Arc<Watch>,
    open: bool,
    opened_by_key: bool,
    hover_since: Option<Instant>,
    left_at: Option<Instant>,
    anim: island::Anim,
    /// Card height of the tab last shown, for fading while it closes.
    card_h: f32,
    tab: Tab,

    hwnd: Option<windows::Win32::Foundation::HWND>,
    region: Option<[i32; 5]>,
    hidden_from_capture: bool,
    placed: Option<[i32; 4]>,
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
        let geist = install_fonts(ctx, store.settings.geist);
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
        stats::spawn(stats_state.clone(), want_stats.clone(), ctx.clone());

        let watch: Arc<Watch> = Default::default();
        watch_cursor(watch.clone(), ctx.clone());

        let (inbox_tx, inbox_rx) = channel();
        let (event_tx, events) = channel();
        let tray = tray::Tray::start(event_tx, ctx.clone());

        let tab = store.settings.last_tab;
        let focus_total = Duration::from_secs(store.settings.focus_minutes as u64 * 60);
        Self {
            images: Images::new(ctx),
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
            clipboard: arboard::Clipboard::new().ok(),
            clip_seq: sys::clipboard_sequence(),
            clip_filter: ClipFilter::All,
            clip_scroll: 0.0,
            copied: None,
            trimmed_at: Instant::now(),
            shelf_selected: None,
            shelf_scroll: 0.0,
            share: None,
            share_error: None,
            share_downloads: 0,
            camera: None,
            camera_frame: 0,
            mic_test_until: None,
            recording: None,
            focus: Focus { phase: FocusPhase::Idle, ends: None, paused: None, total: focus_total },
            hud: None,
            seen_volume_change: None,
            lock_keys: sys::lock_keys(),
            inbox_tx,
            inbox_rx,
            events,
            tray,
            watch,
            open: false,
            opened_by_key: false,
            hover_since: None,
            left_at: None,
            anim: island::Anim::default(),
            card_h: tab.height(),
            tab,
            hwnd: None,
            region: None,
            hidden_from_capture: false,
            placed: None,
            origin: egui::Pos2::ZERO,
            settings_open: false,
            settings_page: settings_win::Page::General,
            settings_query: String::new(),
            city_query: String::new(),
            city_typed_at: None,
            autostart: sys::autostart_enabled(),
            geist,
            quit: false,
            store,
        }
    }

    fn pal(&self) -> theme::Palette {
        theme::Palette::new(self.store.settings.surface, self.store.settings.accent)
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
                    self.show_hud(Hud::Message(if muted { icons::Icon::Mic } else { icons::Icon::MicOff }, if muted { "Mic on" } else { "Mic muted" }.into()));
                }
                tray::Event::Screenshot => self.take_screenshot(),
                tray::Event::Record => self.toggle_recording(),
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
                        title: "Screenshot saved".into(),
                        body: file_name(&p),
                        open: Some(p),
                        ..Default::default()
                    });
                }
                Inbox::Screenshot(Err(e)) => self.show_hud(Hud::Message(icons::Icon::Camera, e)),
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
        let item = LogItem { at: if item.at == 0 { store::now_secs() } else { item.at }, ..item };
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
        let Some(cb) = self.clipboard.as_mut() else { return };
        if let Ok(files) = cb.get().file_list()
            && !files.is_empty()
        {
            self.store.push_clip(Clip::files(files.iter().map(|p| p.display().to_string()).collect()));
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
                if path.exists() || image::save_buffer(&path, &bytes, w, h, image::ColorType::Rgba8).is_ok() {
                    let _ = tx.send(Inbox::ClipImage(Clip { image: Some(name), width: w, height: h, at: store::now_secs(), ..Default::default() }));
                }
            });
        }
    }

    fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<String> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().display().to_string()).filter(|p| !p.is_empty()).collect());
        if dropped.is_empty() {
            return;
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
        let secs = self.store.settings.notification_seconds.max(1) as u64;
        if self.pop.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(secs)) {
            self.pop = None;
        }
    }

    fn check_huds(&mut self) {
        let (volume_hud, lock_hud) = (self.store.settings.volume_hud, self.store.settings.lock_hud);
        let changed = self.audio.state.lock().unwrap().changed_at;
        if changed != self.seen_volume_change {
            self.seen_volume_change = changed;
            if volume_hud && changed.is_some() {
                self.show_hud(Hud::Volume);
            }
        }
        let keys = (self.watch.caps.load(Ordering::Relaxed), self.watch.num.load(Ordering::Relaxed));
        if keys != self.lock_keys {
            if keys.0 != self.lock_keys.0 && lock_hud {
                self.show_hud(Hud::Lock("Caps Lock", keys.0));
            } else if keys.1 != self.lock_keys.1 && lock_hud {
                self.show_hud(Hud::Lock("Num Lock", keys.1));
            }
            self.lock_keys = keys;
        }
        if self.hud.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(1600)) {
            self.hud = None;
        }
    }

    fn tick_focus(&mut self) {
        if !self.focus.running() || self.focus.left() > Duration::ZERO {
            return;
        }
        let s = &self.store.settings;
        let (title, next, mins) = match self.focus.phase {
            FocusPhase::Focus => ("Focus session done", FocusPhase::Break, s.break_minutes),
            _ => ("Break's over", FocusPhase::Idle, s.focus_minutes),
        };
        self.focus.phase = next;
        self.focus.total = Duration::from_secs(mins as u64 * 60);
        self.focus.ends = (next != FocusPhase::Idle).then(|| Instant::now() + self.focus.total);
        self.focus.paused = None;
        let body = if next == FocusPhase::Break { format!("{mins} minute break") } else { "Ready for another round".into() };
        self.log(LogItem { kind: LogKind::Focus, app: "Focus timer".into(), title: title.into(), body, ..Default::default() });
    }

    fn update_art(&mut self, ctx: &egui::Context) {
        let m = self.media.lock().unwrap();
        if m.art_version == self.art_version {
            return;
        }
        self.art_version = m.art_version;
        match &m.art {
            Some(img) => {
                self.art = Some(ctx.load_texture("media-art", (**img).clone(), egui::TextureOptions::LINEAR));
                self.art_glow = Some(ctx.load_texture("media-glow", glow_image(img), egui::TextureOptions::LINEAR));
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
                        title: "Recording saved".into(),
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
        self.store.save();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_events(&ctx);
        self.poll_clipboard();
        self.take_dropped_files(&ctx);
        self.check_notifications();
        self.check_huds();
        self.tick_focus();
        self.update_art(&ctx);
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
                self.log(LogItem { kind: LogKind::Phone, app: "Send to phone".into(), title: "Sent to your phone".into(), body: name, ..Default::default() });
            }
        }

        self.update_open(&ctx);
        self.island(ui);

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
    std::thread::spawn(move || {
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(30));
            tick += 1;
            let zone = *w.zone.lock().unwrap();
            if let (Some((x, y)), Some(zone)) = (sys::cursor_pos(), zone) {
                let inside = zone.contains(egui::pos2(x as f32, y as f32));
                if w.inside.swap(inside, Ordering::Relaxed) != inside {
                    ctx.request_repaint();
                }
            }
            if tick.is_multiple_of(3) {
                let (caps, num) = sys::lock_keys();
                let a = w.caps.swap(caps, Ordering::Relaxed) != caps;
                let b = w.num.swap(num, Ordering::Relaxed) != num;
                if a || b {
                    ctx.request_repaint();
                }
            }
            if tick.is_multiple_of(8) {
                let covered = sys::main_screen_covered();
                if w.covered.swap(covered, Ordering::Relaxed) != covered {
                    ctx.request_repaint();
                }
            }
        }
    });
}

pub fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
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
fn install_fonts(ctx: &egui::Context, want_geist: bool) -> bool {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut fonts = FontDefinitions::default();
    let user = store::data_dir().join("fonts");
    let win = Path::new("C:\\Windows\\Fonts");
    let read = |p: PathBuf| std::fs::read(p).ok();
    let find_user = |names: &[&str]| -> Option<Vec<u8>> {
        names.iter().find_map(|n| ["ttf", "otf"].iter().find_map(|ext| read(user.join(format!("{n}.{ext}")))))
    };
    let geist = if want_geist {
        match (find_user(&["Geist-Regular"]), find_user(&["Geist-Medium", "Geist-Regular"]), find_user(&["Geist-SemiBold"]), find_user(&["Geist-Bold"]), find_user(&["GeistMono-Regular", "GeistMono-Medium"])) {
            (Some(a), Some(b), Some(c), Some(d), Some(e)) => Some([a, b, c, d, e]),
            _ => None,
        }
    } else {
        None
    };
    let using_geist = geist.is_some();
    let [regular, medium, semibold, bold, mono] = geist.unwrap_or_else(|| {
        let get = |f: &str| read(win.join(f)).unwrap_or_default();
        let mono = read(win.join("CascadiaMono.ttf")).unwrap_or_else(|| get("consola.ttf"));
        [get("segoeui.ttf"), get("segoeui.ttf"), get("seguisb.ttf"), get("segoeuib.ttf"), mono]
    });
    let mut add = |name: &str, bytes: Vec<u8>| {
        if !bytes.is_empty() {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        }
    };
    add("b-regular", regular);
    add("b-medium", medium);
    add("b-semibold", semibold);
    add("b-bold", bold);
    add("b-mono", mono);
    let fallbacks = ["seguisym.ttf", "seguiemj.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf"];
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
        let rest: Vec<String> = fonts.families.get(&family).cloned().unwrap_or_default().into_iter().filter(|n| !list.contains(n)).collect();
        list.extend(rest);
        fonts.families.insert(family, list);
    };
    set(FontFamily::Proportional, "b-regular");
    set(FontFamily::Monospace, "b-mono");
    for (fam, first) in [("medium", "b-medium"), ("semibold", "b-semibold"), ("bold", "b-bold")] {
        let mut list = chain(first);
        let rest: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default().into_iter().filter(|n| !list.contains(n)).collect();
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
    let icon = egui::IconData { rgba: logo::logo_rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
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
        ..Default::default()
    };
    eframe::run_native("Brim", options, Box::new(|cc| Ok(Box::new(Brim::new(cc)))))
}
