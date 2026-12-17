//! Phone remote: a small web page on the local network that turns a phone's
//! browser into a touchpad, media keys and a slide clicker for this PC.
//!
//! Off until turned on in the Phone tab. Every phone makes its own random id and
//! asks to join; nothing it sends does anything until that id is allowed in the
//! tab. Plain HTTP on the local network: anyone who can watch that network can
//! see the ids, so it's meant for a home network.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};

/// The same port every time, so a phone's bookmark keeps working.
pub const PORT: u16 = 47824;
const MAX_PENDING: usize = 4;
const PAGE: &str = include_str!("deck.html");

#[derive(Default)]
pub struct Phones {
    /// Ids that may act.
    pub allowed: Vec<String>,
    /// (id, name) of phones waiting to be allowed, oldest first.
    pub pending: Vec<(String, String)>,
    /// The Launcher's six slots (paths, "" for empty), for the phone's Apps view.
    pub apps: Vec<String>,
    /// Game keys held down from a phone, and when the phone last said so.
    held: HashMap<u16, Instant>,
}

/// A held game key is let go if the phone stops repeating it (it went to sleep,
/// or lost the network), so nothing stays pressed.
const HOLD_FOR: Duration = Duration::from_millis(700);

pub struct Deck {
    pub url: String,
    pub qr: ColorImage,
    pub phones: Arc<Mutex<Phones>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Deck {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let keys: Vec<u16> = self
            .phones
            .lock()
            .unwrap()
            .held
            .drain()
            .map(|(k, _)| k)
            .collect();
        for k in keys {
            act(Cmd::Lift(k), &self.phones);
        }
    }
}

pub fn start(allowed: Vec<String>, ctx: egui::Context) -> Result<Deck, String> {
    let ip = crate::phone::lan_ip().ok_or("No network connection found")?;
    let listener = TcpListener::bind((ip, PORT))
        .map_err(|e| crate::i18n::trf("Port {} is busy: {}", &[&(PORT), &(e)]))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let url = format!("http://{ip}:{PORT}/");
    let qr = crate::phone::qr_image(&url)?;
    let phones = Arc::new(Mutex::new(Phones {
        allowed,
        ..Default::default()
    }));
    let stop = Arc::new(AtomicBool::new(false));
    let (phones2, stop2) = (phones.clone(), stop.clone());
    std::thread::spawn(move || {
        while !stop2.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let (phones, ctx) = (phones2.clone(), ctx.clone());
                    std::thread::spawn(move || serve(stream, &phones, &ctx));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(15)),
            }
            let stale: Vec<u16> = {
                let mut ph = phones2.lock().unwrap();
                let old: Vec<u16> = ph
                    .held
                    .iter()
                    .filter(|(_, t)| t.elapsed() > HOLD_FOR)
                    .map(|(k, _)| *k)
                    .collect();
                for k in &old {
                    ph.held.remove(k);
                }
                old
            };
            for k in stale {
                act(Cmd::Lift(k), &phones2);
            }
        }
    });
    Ok(Deck {
        url,
        qr,
        phones,
        stop,
    })
}

fn serve(mut stream: TcpStream, phones: &Mutex<Phones>, ctx: &egui::Context) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            _ => {}
        }
        let line = line.trim_end().to_string();
        if line.is_empty() {
            break;
        }
        if head.len() > 40 {
            return;
        }
        head.push(line);
    }
    let length = head
        .iter()
        .find_map(|h| {
            h.split_once(':')
                .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);
    if length > 512 {
        return;
    }
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let first = head.first().map(String::as_str).unwrap_or("");
    let body = String::from_utf8_lossy(&body);
    let (status, kind, text) = answer(first, &body, phones, ctx);
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

/// The reply to one request: (status, content type, body).
fn answer(
    first: &str,
    body: &str,
    phones: &Mutex<Phones>,
    ctx: &egui::Context,
) -> (&'static str, &'static str, String) {
    const TEXT: &str = "text/plain";
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    match (method, path) {
        ("GET", "/") => return ("200 OK", "text/html; charset=utf-8", PAGE.into()),
        ("POST", "/hello" | "/do" | "/apps") => {}
        _ => return ("404 Not Found", TEXT, String::new()),
    }
    // Body: the phone's id on the first line, then its name or a command.
    let (id, rest) = body.split_once('\n').unwrap_or((body, ""));
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return ("400 Bad Request", TEXT, String::new());
    }
    let mut ph = phones.lock().unwrap();
    let allowed = ph.allowed.iter().any(|a| a == id);
    if path == "/hello" {
        if allowed {
            return ("200 OK", TEXT, "ok".into());
        }
        if !ph.pending.iter().any(|(p, _)| p == id) {
            if ph.pending.len() >= MAX_PENDING {
                ph.pending.remove(0);
            }
            let name: String = rest.chars().filter(|c| !c.is_control()).take(40).collect();
            let name = match name.trim() {
                "" => "A phone".to_string(),
                n => n.to_string(),
            };
            ph.pending.push((id.to_string(), name));
            ctx.request_repaint();
        }
        return ("200 OK", TEXT, "wait".into());
    }
    if !allowed {
        return ("403 Forbidden", TEXT, String::new());
    }
    if path == "/apps" {
        // One name per slot, empty for an empty slot.
        let names: Vec<String> = ph.apps.iter().map(|p| app_name(p)).collect();
        return (
            "200 OK",
            TEXT,
            names.join(
                "
",
            ),
        );
    }
    drop(ph);
    match parse(rest) {
        Some(cmd) => {
            act(cmd, phones);
            ("204 No Content", TEXT, String::new())
        }
        None => ("400 Bad Request", TEXT, String::new()),
    }
}

#[derive(Debug, PartialEq)]
enum Cmd {
    Move(i32, i32),
    Click { right: bool },
    Scroll(i32),
    Key(u16),
    Open(usize),
    Hold(u16),
    Lift(u16),
}

/// A slot's name as the phone shows it: the file or folder name, without .exe/.lnk.
fn app_name(path: &str) -> String {
    let p = std::path::Path::new(path);
    let name = match p.extension().and_then(|e| e.to_str()) {
        Some("exe" | "lnk" | "url") => p.file_stem(),
        _ => p.file_name(),
    };
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .replace('\n', " ")
}

/// The keys the game pad may hold.
fn game_key(name: &str) -> Option<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    Some(
        match name {
            "up" => VK_UP,
            "down" => VK_DOWN,
            "left" => VK_LEFT,
            "right" => VK_RIGHT,
            "space" => VK_SPACE,
            "enter" => VK_RETURN,
            "escape" => VK_ESCAPE,
            _ => return None,
        }
        .0,
    )
}

/// "move 12 -3", "click left", "scroll -2", "key play".
fn parse(line: &str) -> Option<Cmd> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut w = line.split_whitespace();
    let num = |s: Option<&str>| s?.parse::<i32>().ok().map(|v| v.clamp(-400, 400));
    Some(match w.next()? {
        "move" => Cmd::Move(num(w.next())?, num(w.next())?),
        "click" => Cmd::Click {
            right: w.next()? == "right",
        },
        "scroll" => Cmd::Scroll(num(w.next())?),
        "open" => Cmd::Open(w.next()?.parse::<usize>().ok().filter(|n| *n < 6)?),
        "hold" => Cmd::Hold(game_key(w.next()?)?),
        "lift" => Cmd::Lift(game_key(w.next()?)?),
        "key" => Cmd::Key(
            match w.next()? {
                "play" => VK_MEDIA_PLAY_PAUSE,
                "next" => VK_MEDIA_NEXT_TRACK,
                "prev" => VK_MEDIA_PREV_TRACK,
                "louder" => VK_VOLUME_UP,
                "quieter" => VK_VOLUME_DOWN,
                "mute" => VK_VOLUME_MUTE,
                "right" => VK_RIGHT,
                "left" => VK_LEFT,
                _ => return None,
            }
            .0,
        ),
        _ => return None,
    })
}

fn act(cmd: Cmd, phones: &Mutex<Phones>) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mouse = |dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                ..Default::default()
            },
        },
    };
    let inputs = match cmd {
        Cmd::Move(dx, dy) => vec![mouse(dx, dy, 0, MOUSEEVENTF_MOVE)],
        Cmd::Click { right: false } => vec![
            mouse(0, 0, 0, MOUSEEVENTF_LEFTDOWN),
            mouse(0, 0, 0, MOUSEEVENTF_LEFTUP),
        ],
        Cmd::Click { right: true } => vec![
            mouse(0, 0, 0, MOUSEEVENTF_RIGHTDOWN),
            mouse(0, 0, 0, MOUSEEVENTF_RIGHTUP),
        ],
        // One wheel notch is 120; the page sends notches.
        Cmd::Scroll(n) => vec![mouse(0, 0, n * 120, MOUSEEVENTF_WHEEL)],
        Cmd::Key(vk) => vec![key(vk, false), key(vk, true)],
        Cmd::Open(n) => {
            let path = phones
                .lock()
                .unwrap()
                .apps
                .get(n)
                .cloned()
                .unwrap_or_default();
            if !path.is_empty() {
                crate::sys::open(&path);
            }
            return;
        }
        // Repeats only refresh the time; the key goes down once.
        Cmd::Hold(vk) => match phones.lock().unwrap().held.insert(vk, Instant::now()) {
            Some(_) => return,
            None => vec![key(vk, false)],
        },
        Cmd::Lift(vk) => {
            phones.lock().unwrap().held.remove(&vk);
            vec![key(vk, true)]
        }
    };
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowed_phones_act() {
        let ctx = egui::Context::default();
        let phones = Mutex::new(Phones::default());
        let id = "0123456789abcdef0123456789abcdef";
        // Unknown phones wait, once each, and their commands are refused.
        let hello = format!("{id}\nPixel 8");
        assert_eq!(
            answer("POST /hello HTTP/1.1", &hello, &phones, &ctx).2,
            "wait"
        );
        assert_eq!(
            answer("POST /hello HTTP/1.1", &hello, &phones, &ctx).2,
            "wait"
        );
        assert_eq!(
            phones.lock().unwrap().pending,
            [(id.into(), "Pixel 8".into())]
        );
        let cmd = format!("{id}\nkey nothing");
        assert_eq!(
            answer("POST /do HTTP/1.1", &cmd, &phones, &ctx).0,
            "403 Forbidden"
        );
        phones.lock().unwrap().allowed.push(id.into());
        assert_eq!(
            answer("POST /hello HTTP/1.1", &hello, &phones, &ctx).2,
            "ok"
        );
        // A bad command from an allowed phone is refused before it reaches Windows.
        assert_eq!(
            answer("POST /do HTTP/1.1", &cmd, &phones, &ctx).0,
            "400 Bad Request"
        );
        assert_eq!(
            answer("POST /do HTTP/1.1", "short\nkey play", &phones, &ctx).0,
            "400 Bad Request"
        );
        assert_eq!(
            answer("GET /x HTTP/1.1", "", &phones, &ctx).0,
            "404 Not Found"
        );
        // The Apps view gets slot names, empty slots kept in place.
        phones.lock().unwrap().apps = vec![
            r"C:\Apps\Spotify.exe".into(),
            String::new(),
            r"D:\Music".into(),
        ];
        let apps = answer("POST /apps HTTP/1.1", &hello, &phones, &ctx).2;
        assert_eq!(
            apps,
            "Spotify

Music"
        );
    }

    #[test]
    fn parses_commands() {
        assert_eq!(parse("move 12 -3"), Some(Cmd::Move(12, -3)));
        assert_eq!(parse("move 9999 0"), Some(Cmd::Move(400, 0)));
        assert_eq!(parse("click right"), Some(Cmd::Click { right: true }));
        assert_eq!(parse("scroll -2"), Some(Cmd::Scroll(-2)));
        assert!(matches!(parse("key play"), Some(Cmd::Key(_))));
        assert_eq!(parse("key rm"), None);
        assert_eq!(parse("move 1"), None);
        assert_eq!(parse("open 2"), Some(Cmd::Open(2)));
        assert_eq!(parse("open 6"), None);
        assert!(matches!(parse("hold space"), Some(Cmd::Hold(_))));
        assert_eq!(parse("hold f4"), None, "only the game pad's keys");
    }
}
