//! The tray icon with its menu, and the global hotkeys. Both report through
//! one channel and wake the UI.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use eframe::egui;
use global_hotkey::hotkey::{HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    ToggleCard,
    PlayPause,
    ToggleHidden,
    MicMute,
    Screenshot,
    Record,
    PickColor,
    FocusTimer,
    NextOutput,
    PowerMode,
    NewReminder,
    /// Open launcher slot 0..6.
    Slot(u8),
    ObsRecord,
    ObsStream,
    Settings,
    Quit,
}

/// The shortcuts, as shown in Settings → Keys. An empty one is unset.
/// New entries go at the end: saved shortcuts are matched by position.
pub const KEYS: [(&str, &str, Event); 19] = [
    (
        "Ctrl + Alt + N",
        "Open or close the card",
        Event::ToggleCard,
    ),
    ("Ctrl + Alt + P", "Play or pause", Event::PlayPause),
    (
        "Ctrl + Alt + H",
        "Hide or show the island",
        Event::ToggleHidden,
    ),
    (
        "Ctrl + Alt + M",
        "Mute or unmute the microphone",
        Event::MicMute,
    ),
    (
        "Ctrl + Alt + S",
        "Screenshot of every screen, to Pictures and the shelf",
        Event::Screenshot,
    ),
    (
        "Ctrl + Alt + Shift + R",
        "Start or stop recording the screen",
        Event::Record,
    ),
    (
        "Ctrl + Alt + C",
        "Copy the colour under the pointer",
        Event::PickColor,
    ),
    (
        "Ctrl + Alt + T",
        "Start, pause or resume the focus timer",
        Event::FocusTimer,
    ),
    (
        "Ctrl + Alt + O",
        "Switch to the next sound output",
        Event::NextOutput,
    ),
    (
        "Ctrl + Alt + B",
        "Cycle the Windows power mode",
        Event::PowerMode,
    ),
    ("Ctrl + Alt + R", "New reminder", Event::NewReminder),
    ("", "Open launcher slot 1", Event::Slot(0)),
    ("", "Open launcher slot 2", Event::Slot(1)),
    ("", "Open launcher slot 3", Event::Slot(2)),
    ("", "Open launcher slot 4", Event::Slot(3)),
    ("", "Open launcher slot 5", Event::Slot(4)),
    ("", "Open launcher slot 6", Event::Slot(5)),
    ("", "Start or stop recording in OBS", Event::ObsRecord),
    ("", "Go live or end the stream in OBS", Event::ObsStream),
];

pub struct Tray {
    _icon: TrayIcon,
    keys: Option<GlobalHotKeyManager>,
    held: Vec<HotKey>,
    map: Arc<Mutex<Vec<(u32, Event)>>>,
    hide: CheckMenuItem,
    /// Shortcuts (indices into KEYS) another app already holds.
    pub taken: Vec<usize>,
}

impl Tray {
    pub fn start(tx: Sender<Event>, ctx: egui::Context, saved: &[String]) -> Option<Self> {
        let open = MenuItem::new(crate::i18n::tr("Open Brim"), true, None);
        let settings = MenuItem::new(crate::i18n::tr("Settings…"), true, None);
        let hide = CheckMenuItem::new(crate::i18n::tr("Hide the island"), true, false, None);
        let quit = MenuItem::new(crate::i18n::tr("Quit Brim"), true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[
            &open,
            &settings,
            &hide,
            &PredefinedMenuItem::separator(),
            &quit,
        ]);

        let ids = [
            (open.id().clone(), Event::ToggleCard),
            (settings.id().clone(), Event::Settings),
            (hide.id().clone(), Event::ToggleHidden),
            (quit.id().clone(), Event::Quit),
        ];
        {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                if let Some((_, ev)) = ids.iter().find(|(id, _)| *id == e.id) {
                    let _ = tx.send(*ev);
                    ctx.request_repaint();
                }
            }));
        }
        {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = e
                {
                    let _ = tx.send(Event::ToggleCard);
                    ctx.request_repaint();
                }
            }));
        }
        let rgba = crate::logo::logo_rgba(32);
        let icon = TrayIconBuilder::new()
            .with_icon(tray_icon::Icon::from_rgba(rgba, 32, 32).ok()?)
            .with_tooltip("Brim")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;

        // Hotkeys: registered from the saved list, re-registered by `rebind`.
        let map: Arc<Mutex<Vec<(u32, Event)>>> = Default::default();
        {
            let map = map.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed
                    && let Some((_, ev)) = map.lock().unwrap().iter().find(|(id, _)| *id == e.id)
                {
                    let _ = tx.send(*ev);
                    ctx.request_repaint();
                }
            }));
        }
        let mut tray = Self {
            _icon: icon,
            keys: GlobalHotKeyManager::new().ok(),
            held: Vec::new(),
            map,
            hide,
            taken: Vec::new(),
        };
        tray.rebind(saved);
        Some(tray)
    }

    /// Register `saved` (one per entry of KEYS, like "Ctrl + Alt + N") in place of
    /// the current shortcuts. Ones another app holds, or that don't parse, go in `taken`.
    pub fn rebind(&mut self, saved: &[String]) {
        let Some(m) = &self.keys else { return };
        let _ = m.unregister_all(&self.held);
        self.held.clear();
        self.taken.clear();
        let mut map = self.map.lock().unwrap();
        map.clear();
        for (i, (_, _, ev)) in KEYS.iter().enumerate() {
            let text = saved.get(i).map_or(KEYS[i].0, String::as_str);
            if text.trim().is_empty() {
                continue; // unset
            }
            match parse(text) {
                Some(hk) if m.register(hk).is_ok() => {
                    self.held.push(hk);
                    map.push((hk.id(), *ev));
                }
                _ => self.taken.push(i),
            }
        }
    }

    pub fn set_hidden(&self, hidden: bool) {
        if self.hide.is_checked() != hidden {
            self.hide.set_checked(hidden);
        }
    }
}

/// "Ctrl + Alt + N" as a hotkey. It must hold Ctrl or Alt, so a shortcut can't
/// swallow plain typing.
pub fn parse(text: &str) -> Option<HotKey> {
    let hk: HotKey = text.replace(' ', "").parse().ok()?;
    hk.mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT)
        .then_some(hk)
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcuts_parse_and_need_ctrl_or_alt() {
        for (keys, _, _) in super::KEYS {
            assert!(keys.is_empty() || super::parse(keys).is_some(), "{keys}");
        }
        let set: Vec<_> = super::KEYS
            .iter()
            .map(|k| k.0)
            .filter(|k| !k.is_empty())
            .collect();
        assert!(
            set.iter().enumerate().all(|(i, k)| !set[..i].contains(k)),
            "no shortcut twice"
        );
        assert!(super::parse("Ctrl + Shift + F5").is_some());
        assert!(super::parse("Shift + A").is_none());
        assert!(super::parse("N").is_none());
    }
}
