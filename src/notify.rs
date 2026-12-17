//! Mirrors Windows toast notifications into the notch, through the
//! UserNotificationListener API. Windows asks the person once for access.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

#[derive(Clone)]
pub struct Note {
    pub id: u32,
    pub app: String,
    /// The sending app's id, to open it and to find its icon.
    pub aumid: String,
    /// When it arrived (seconds since 1970).
    pub at: u64,
    pub title: String,
    pub body: String,
}

#[derive(Default)]
pub struct NotifyState {
    pub notes: Vec<Note>,
    /// Why notifications can't be shown, if they can't.
    pub error: Option<String>,
    /// The newest note that arrived since the last check (for the peek).
    pub fresh: Option<Note>,
}

pub enum NotifyCmd {
    Dismiss(u32),
    ClearAll,
}

pub fn spawn(
    state: Arc<Mutex<NotifyState>>,
    enabled: Arc<AtomicBool>,
    rx: Receiver<NotifyCmd>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let mut listener: Option<UserNotificationListener> = None;
        let mut seen: HashSet<u32> = HashSet::new();
        let mut first = true;
        let mut cache: HashMap<u32, Note> = HashMap::new();
        loop {
            if enabled.load(Ordering::Relaxed) {
                if listener.is_none() {
                    match connect() {
                        Ok(l) => listener = Some(l),
                        Err(e) => {
                            state.lock().unwrap().error = Some(e);
                            ctx.request_repaint();
                        }
                    }
                }
                if let Some(l) = &listener {
                    match read_all(l, &mut cache) {
                        Ok(notes) => {
                            let fresh = notes.iter().find(|n| !seen.contains(&n.id)).cloned();
                            let ids: HashSet<u32> = notes.iter().map(|n| n.id).collect();
                            let mut s = state.lock().unwrap();
                            let changed = ids != seen || s.error.is_some();
                            if !first && fresh.is_some() {
                                s.fresh = fresh;
                            }
                            s.notes = notes;
                            s.error = None;
                            seen = ids;
                            first = false;
                            if changed {
                                ctx.request_repaint();
                            }
                        }
                        Err(e) => state.lock().unwrap().error = Some(e.message().to_string()),
                    }
                }
            }

            match rx.recv_timeout(Duration::from_millis(2500)) {
                Ok(cmd) => {
                    if let Some(l) = &listener {
                        let _ = match cmd {
                            NotifyCmd::Dismiss(id) => l.RemoveNotification(id),
                            NotifyCmd::ClearAll => l.ClearNotifications(),
                        };
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

fn connect() -> Result<UserNotificationListener, String> {
    let l = UserNotificationListener::Current().map_err(|e| {
        crate::i18n::trf("Windows refused notification access to this app ({}). Windows only shares notifications with packaged (MSIX) apps.", &[&(e.message())])
    })?;
    let status = l
        .RequestAccessAsync()
        .and_then(|op| op.join())
        .map_err(|e| e.message().to_string())?;
    if status == UserNotificationListenerAccessStatus::Allowed {
        Ok(l)
    } else {
        Err("Notification access is denied. Allow it in Windows Settings > Privacy & security > Notifications.".into())
    }
}

/// All current notifications, newest first. Only ones not seen before are read in
/// full; the rest come from `cache`, which keeps polling cheap.
fn read_all(
    l: &UserNotificationListener,
    cache: &mut HashMap<u32, Note>,
) -> windows::core::Result<Vec<Note>> {
    let list = l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    let mut notes = Vec::new();
    for n in list {
        let Ok(id) = n.Id() else { continue };
        if let Some(note) = cache.get(&id) {
            notes.push(note.clone());
        } else if let Ok(note) = read_one(&n) {
            cache.insert(id, note.clone());
            notes.push(note);
        }
    }
    cache.retain(|id, _| notes.iter().any(|n| n.id == *id));
    notes.reverse(); // newest first
    Ok(notes)
}

fn read_one(n: &UserNotification) -> windows::core::Result<Note> {
    let info = n.AppInfo()?.DisplayInfo()?;
    let app = info.DisplayName()?.to_string_lossy();
    let binding = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let texts: Vec<String> = binding
        .GetTextElements()?
        .into_iter()
        .filter_map(|t| t.Text().ok())
        .map(|t| t.to_string_lossy())
        .collect();
    let aumid = n
        .AppInfo()?
        .AppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    // WinRT time is 100 ns ticks since 1601.
    let at = n
        .CreationTime()
        .map(|t| ((t.universal_time - 116_444_736_000_000_000).max(0) / 10_000_000) as u64)
        .unwrap_or_else(|_| crate::store::now_secs());
    Ok(Note {
        id: n.Id()?,
        aumid,
        at,
        app,
        title: texts.first().cloned().unwrap_or_default(),
        body: texts.get(1..).map(|t| t.join("\n")).unwrap_or_default(),
    })
}
