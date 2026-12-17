//! OBS Studio through its built-in WebSocket server (obs-websocket 5): whether it
//! records or streams, for how long, and which scene, for the pill; and toggling
//! them from hotkeys. The port and password are read from OBS's own settings on
//! this PC unless typed in Settings.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use eframe::egui;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::Message;

#[derive(Default, Clone)]
pub struct Obs {
    pub connected: bool,
    pub error: Option<String>,
    /// Elapsed recording / streaming time as of `sampled`, when on.
    pub recording: Option<Duration>,
    pub streaming: Option<Duration>,
    pub sampled: Option<Instant>,
    pub scene: String,
}

impl Obs {
    /// Recording or streaming time now, counting on from the last reading.
    pub fn elapsed(&self, d: Option<Duration>) -> Option<Duration> {
        Some(d? + self.sampled.map_or(Duration::ZERO, |t| t.elapsed()))
    }
}

pub enum ObsCmd {
    ToggleRecord,
    ToggleStream,
}

/// Where to connect: (port, password). From OBS's config file, or typed.
pub type Target = Option<(u16, String)>;

/// OBS's own server settings on this PC, if it has them and the server is on.
pub fn from_obs_config() -> Option<(u16, String)> {
    let path = crate::store::data_dir()
        .parent()?
        .join(r"obs-studio\plugin_config\obs-websocket\config.json");
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if v["server_enabled"].as_bool() == Some(false) {
        return None;
    }
    let port = v["server_port"].as_u64().unwrap_or(4455) as u16;
    let password = if v["auth_required"].as_bool() == Some(false) {
        String::new()
    } else {
        v["server_password"].as_str().unwrap_or("").to_string()
    };
    Some((port, password))
}

/// obs-websocket's answer to its challenge: base64(sha256(base64(sha256(password + salt)) + challenge)).
pub fn auth(password: &str, salt: &str, challenge: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(Sha256::digest(format!("{password}{salt}")));
    b64.encode(Sha256::digest(format!("{secret}{challenge}")))
}

/// Keep a connection while `target` says where; retry every few seconds.
pub fn spawn(
    state: Arc<Mutex<Obs>>,
    target: Arc<Mutex<Target>>,
    rx: Receiver<ObsCmd>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        loop {
            let Some((port, password)) = target.lock().unwrap().clone() else {
                *state.lock().unwrap() = Obs::default();
                while rx.try_recv().is_ok() {}
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };
            if let Err(e) = session(&state, &target, port, &password, &rx, &ctx) {
                *state.lock().unwrap() = Obs {
                    error: Some(e),
                    ..Default::default()
                };
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

fn session(
    state: &Arc<Mutex<Obs>>,
    target: &Arc<Mutex<Target>>,
    port: u16,
    password: &str,
    rx: &Receiver<ObsCmd>,
    ctx: &egui::Context,
) -> Result<(), String> {
    let stream = std::net::TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(),
        Duration::from_secs(2),
    )
    .map_err(|_| "OBS isn't running, or its WebSocket server is off".to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    let (mut ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}"), stream)
        .map_err(|e| crate::i18n::trf("OBS didn't answer: {}", &[&(e)]))?;
    // Short reads from here on, so commands go out promptly between messages.
    ws.get_mut()
        .set_read_timeout(Some(Duration::from_millis(250)))
        .ok();
    let read =
        |ws: &mut tungstenite::WebSocket<std::net::TcpStream>| -> Result<Option<Value>, String> {
            match ws.read() {
                Ok(Message::Text(t)) => Ok(serde_json::from_str(t.as_str()).ok()),
                Ok(_) => Ok(None),
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    Ok(None)
                }
                Err(e) => Err(crate::i18n::trf("OBS closed the connection: {}", &[&(e)])),
            }
        };
    let send = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, v: Value| {
        ws.send(Message::Text(v.to_string().into()))
            .map_err(|e| e.to_string())
    };
    // Hello (op 0), then Identify (op 1) with the answer to its challenge.
    let hello = loop {
        if let Some(v) = read(&mut ws)?
            && v["op"] == 0
        {
            break v;
        }
    };
    let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
    if let Some(a) = hello["d"]["authentication"].as_object() {
        identify["authentication"] = json!(auth(
            password,
            a["salt"].as_str().unwrap_or(""),
            a["challenge"].as_str().unwrap_or("")
        ));
    }
    send(&mut ws, json!({ "op": 1, "d": identify }))?;
    let started = Instant::now();
    loop {
        match read(&mut ws)? {
            Some(v) if v["op"] == 2 => break,
            _ if started.elapsed() > Duration::from_secs(5) => {
                return Err("OBS refused the password".into());
            }
            _ => {}
        }
    }
    state.lock().unwrap().error = None;
    let mut asked = Instant::now() - Duration::from_secs(10);
    let here = target.lock().unwrap().clone();
    while *target.lock().unwrap() == here {
        match rx.try_recv() {
            Ok(ObsCmd::ToggleRecord) => send(
                &mut ws,
                json!({ "op": 6, "d": { "requestType": "ToggleRecord", "requestId": "rec" } }),
            )?,
            Ok(ObsCmd::ToggleStream) => send(
                &mut ws,
                json!({ "op": 6, "d": { "requestType": "ToggleStream", "requestId": "live" } }),
            )?,
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return Ok(()),
        }
        if asked.elapsed() >= Duration::from_secs(2) {
            asked = Instant::now();
            for (kind, id) in [
                ("GetRecordStatus", "s-rec"),
                ("GetStreamStatus", "s-live"),
                ("GetCurrentProgramScene", "s-scene"),
            ] {
                send(
                    &mut ws,
                    json!({ "op": 6, "d": { "requestType": kind, "requestId": id } }),
                )?;
            }
        }
        // Responses (op 7) to the status requests.
        if let Some(v) = read(&mut ws)?
            && v["op"] == 7
        {
            let d = &v["d"]["responseData"];
            let on = |d: &Value| {
                (d["outputActive"].as_bool() == Some(true))
                    .then(|| Duration::from_millis(d["outputDuration"].as_u64().unwrap_or(0)))
            };
            let mut s = state.lock().unwrap();
            s.connected = true;
            match v["d"]["requestId"].as_str() {
                Some("s-rec") => (s.recording, s.sampled) = (on(d), Some(Instant::now())),
                Some("s-live") => (s.streaming, s.sampled) = (on(d), Some(Instant::now())),
                Some("s-scene") => {
                    s.scene = d["currentProgramSceneName"]
                        .as_str()
                        .or(d["sceneName"].as_str())
                        .unwrap_or("")
                        .to_string()
                }
                _ => {}
            }
            ctx.request_repaint();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn answers_the_challenge() {
        // The protocol's two rounds, done step by step, and the length of a base64 SHA-256.
        use base64::Engine;
        use sha2::{Digest, Sha256};
        let b64 = base64::engine::general_purpose::STANDARD;
        let secret = b64.encode(Sha256::digest("supersecretPZVbYpvAnZut2SS6JNJytDm9"));
        let want = b64.encode(Sha256::digest(format!("{secret}ztTBnnuqrqaKDzRM3xcVdbYm")));
        assert_eq!(
            super::auth(
                "supersecret",
                "PZVbYpvAnZut2SS6JNJytDm9",
                "ztTBnnuqrqaKDzRM3xcVdbYm"
            ),
            want
        );
        assert_eq!(want.len(), 44);
    }
}
