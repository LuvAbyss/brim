//! The tray icon with its menu, and the global hotkeys. Both report through
//! one channel and wake the UI.

use std::sync::mpsc::Sender;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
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
    Settings,
    Quit,
}

/// The shortcuts, as shown in Settings → Keys.
pub const KEYS: [(&str, &str, Event); 6] = [
    ("Ctrl + Alt + N", "Open or close the card", Event::ToggleCard),
    ("Ctrl + Alt + P", "Play or pause", Event::PlayPause),
    ("Ctrl + Alt + H", "Hide or show the island", Event::ToggleHidden),
    ("Ctrl + Alt + M", "Mute or unmute the microphone", Event::MicMute),
    ("Ctrl + Alt + S", "Take a screenshot", Event::Screenshot),
    ("Ctrl + Alt + Shift + R", "Start or stop recording the screen", Event::Record),
];

pub struct Tray {
    _icon: TrayIcon,
    _keys: Option<GlobalHotKeyManager>,
    hide: CheckMenuItem,
    /// Shortcuts another app already holds.
    pub taken: Vec<&'static str>,
}

impl Tray {
    pub fn start(tx: Sender<Event>, ctx: egui::Context) -> Option<Self> {
        let open = MenuItem::new("Open Brim", true, None);
        let settings = MenuItem::new("Settings…", true, None);
        let hide = CheckMenuItem::new("Hide the island", true, false, None);
        let quit = MenuItem::new("Quit Brim", true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[&open, &settings, &hide, &PredefinedMenuItem::separator(), &quit]);

        let ids = [(open.id().clone(), Event::ToggleCard), (settings.id().clone(), Event::Settings), (hide.id().clone(), Event::ToggleHidden), (quit.id().clone(), Event::Quit)];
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
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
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

        // Hotkeys.
        let mut taken = Vec::new();
        let keys = GlobalHotKeyManager::new().ok();
        let ctrl_alt = Modifiers::CONTROL | Modifiers::ALT;
        let defs = [
            (HotKey::new(Some(ctrl_alt), Code::KeyN), 0),
            (HotKey::new(Some(ctrl_alt), Code::KeyP), 1),
            (HotKey::new(Some(ctrl_alt), Code::KeyH), 2),
            (HotKey::new(Some(ctrl_alt), Code::KeyM), 3),
            (HotKey::new(Some(ctrl_alt), Code::KeyS), 4),
            (HotKey::new(Some(ctrl_alt | Modifiers::SHIFT), Code::KeyR), 5),
        ];
        if let Some(m) = &keys {
            for (hk, i) in &defs {
                if m.register(*hk).is_err() {
                    taken.push(KEYS[*i].0);
                }
            }
        }
        let map: Vec<(u32, Event)> = defs.iter().map(|(hk, i)| (hk.id(), KEYS[*i].2)).collect();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed
                && let Some((_, ev)) = map.iter().find(|(id, _)| *id == e.id)
            {
                let _ = tx.send(*ev);
                ctx.request_repaint();
            }
        }));
        Some(Self { _icon: icon, _keys: keys, hide, taken })
    }

    pub fn set_hidden(&self, hidden: bool) {
        if self.hide.is_checked() != hidden {
            self.hide.set_checked(hidden);
        }
    }
}
