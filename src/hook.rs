//! A local endpoint scripts can post a notice to, shown on the island:
//!   curl -X POST http://127.0.0.1:47823/notify -H "Content-Type: application/json" \
//!        -d "{\"title\":\"Build done\",\"body\":\"3 warnings\"}"
//! Add "file": "C:\\path\\to\\render.mp4" (JSON-escaped) to put a finished file on the shelf too
//! (then the title may be left out).
//! Only this PC can reach it (127.0.0.1). Requests from web pages carry an Origin
//! header and are refused, and JSON bodies force browsers into a preflight we never
//! answer, so a site can't post to it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;

use crate::Inbox;
use crate::store::{LogItem, LogKind};

pub const PORT: u16 = 47823; // the default; Settings can change it

/// What a request brings.
#[derive(Debug)]
pub enum Post {
    Notice(LogItem),
    Agent(AgentEvent),
}

/// One hook call from a coding agent (Claude Code's hook input, or the same shape
/// from your own harness), POSTed to /agent.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentEvent {
    /// Which agent: the X-Agent header, or "Claude Code".
    pub agent: String,
    pub session: String,
    /// The folder it works in, by its last name.
    pub project: String,
    /// The hook: UserPromptSubmit, PreToolUse, Notification, Stop, SessionEnd…
    pub kind: String,
    pub message: String,
}
const MAX_BODY: usize = 16 * 1024;

/// Listen until the app ends. A port another app holds is reported once and given up.
pub fn start(port: u16, tx: Sender<Inbox>, ctx: egui::Context) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| crate::i18n::trf("Port {} is busy: {}", &[&(port), &(e)]))?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            match serve(stream) {
                Some(Post::Notice(item)) => {
                    if let Some(file) = &item.open {
                        let _ = tx.send(Inbox::ShelfFiles(vec![file.clone()]));
                    }
                    let _ = tx.send(Inbox::Notice(item));
                }
                Some(Post::Agent(ev)) => {
                    let _ = tx.send(Inbox::Agent(ev));
                }
                None => continue,
            }
            ctx.request_repaint();
        }
    });
    Ok(())
}

fn serve(mut stream: TcpStream) -> Option<Post> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 || head.len() > 64 {
            return None;
        }
        let line = line.trim_end().to_string();
        if line.is_empty() {
            break;
        }
        head.push(line);
    }
    let mut body = Vec::new();
    let length = head.iter().find_map(|h| {
        h.split_once(':')
            .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
    });
    if let Some(n) = length.filter(|n| *n <= MAX_BODY) {
        body.resize(n, 0);
        reader.read_exact(&mut body).ok()?;
    }
    let (status, item) = match request(&head, &body, length) {
        Ok(item) => ("204 No Content", Some(item)),
        Err(status) => (status, None),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    item
}

/// Check one request and read the notice out of it, or say what's wrong.
fn request(head: &[String], body: &[u8], length: Option<usize>) -> Result<Post, &'static str> {
    let first = head.first().ok_or("400 Bad Request")?;
    let header = |name: &str| {
        head[1..].iter().find_map(|h| {
            h.split_once(':')
                .filter(|(k, _)| k.trim().eq_ignore_ascii_case(name))
                .map(|(_, v)| v.trim().to_string())
        })
    };
    if header("origin").is_some() {
        return Err("403 Forbidden"); // a web page
    }
    let mut parts = first.split_whitespace();
    if parts.next() != Some("POST") {
        return Err("405 Method Not Allowed");
    }
    let path = parts
        .next()
        .map(|p| p.split('?').next().unwrap_or(p))
        .unwrap_or("");
    if path != "/notify" && path != "/agent" {
        return Err("404 Not Found");
    }
    if !header("content-type")
        .is_some_and(|t| t.to_ascii_lowercase().starts_with("application/json"))
    {
        return Err("415 Unsupported Media Type");
    }
    if length.is_none_or(|n| n > MAX_BODY) {
        return Err("413 Content Too Large");
    }
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| "400 Bad Request")?;
    if path == "/agent" {
        let text = |k: &str, max: usize| {
            v.get(k)
                .and_then(|x| x.as_str())
                .map(|s| s.chars().take(max).collect::<String>())
                .unwrap_or_default()
        };
        let kind = text("hook_event_name", 40);
        if kind.is_empty() {
            return Err("400 Bad Request");
        }
        let cwd = text("cwd", 400);
        let project = cwd
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_string();
        let agent = header("x-agent")
            .map(|a| a.chars().take(30).collect())
            .unwrap_or_else(|| "Claude Code".into());
        return Ok(Post::Agent(AgentEvent {
            agent,
            session: text("session_id", 80),
            project,
            kind,
            message: text("message", 300),
        }));
    }
    let field = |k: &str, max: usize| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(|s| s.chars().take(max).collect::<String>())
            .unwrap_or_default()
    };
    // A file to put on the shelf: it must be there, and be a file.
    let file = Some(field("file", 1024)).filter(|f| !f.trim().is_empty());
    if file
        .as_ref()
        .is_some_and(|f| !std::path::Path::new(f).is_file())
    {
        return Err("422 Unprocessable Content");
    }
    let mut title = field("title", 120);
    if title.trim().is_empty() {
        let Some(f) = &file else {
            return Err("400 Bad Request");
        };
        title = std::path::Path::new(f)
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    }
    let app = field("app", 40);
    Ok(Post::Notice(LogItem {
        kind: LogKind::Notification,
        app: if app.trim().is_empty() {
            "Script".into()
        } else {
            app
        },
        title,
        body: field("body", 400),
        open: file,
        ..Default::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::{Post, request};

    fn notice(p: Result<Post, &'static str>) -> crate::store::LogItem {
        match p {
            Ok(Post::Notice(item)) => item,
            _ => panic!("not a notice"),
        }
    }

    fn head(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn takes_notices_and_refuses_web_pages() {
        let body = br#"{"title":"Build done","body":"3 warnings","app":"cargo"}"#;
        let ok = head(&[
            "POST /notify HTTP/1.1",
            "Content-Type: application/json",
            "Content-Length: 55",
        ]);
        let item = notice(request(&ok, body, Some(body.len())));
        assert_eq!(
            (item.title.as_str(), item.body.as_str(), item.app.as_str()),
            ("Build done", "3 warnings", "cargo")
        );

        let mut web = ok.clone();
        web.push("Origin: https://example.com".into());
        assert_eq!(
            request(&web, body, Some(body.len())).unwrap_err(),
            "403 Forbidden"
        );
        let form = head(&[
            "POST /notify HTTP/1.1",
            "Content-Type: text/plain",
            "Content-Length: 55",
        ]);
        assert_eq!(
            request(&form, body, Some(body.len())).unwrap_err(),
            "415 Unsupported Media Type"
        );
        let get = head(&["GET /notify?title=x HTTP/1.1"]);
        assert_eq!(
            request(&get, b"", None).unwrap_err(),
            "405 Method Not Allowed"
        );
        assert_eq!(
            request(&ok, br#"{"body":"no title"}"#, Some(19)).unwrap_err(),
            "400 Bad Request"
        );
        assert_eq!(
            request(&ok, b"not json", Some(8)).unwrap_err(),
            "400 Bad Request"
        );
        let missing = br#"{"file":"C:\\no\\such\\file.mp4"}"#;
        assert_eq!(
            request(&ok, missing, Some(missing.len())).unwrap_err(),
            "422 Unprocessable Content"
        );
        let real = format!(
            r#"{{"file":{}}}"#,
            serde_json::to_string(&std::env::current_exe().unwrap().display().to_string()).unwrap()
        );
        let item = notice(request(&ok, real.as_bytes(), Some(real.len())));
        assert!(
            item.title.ends_with(".exe") && item.open.is_some(),
            "a file alone names the notice"
        );
    }

    #[test]
    fn takes_agent_hooks() {
        let head = |p: &str| {
            vec![
                format!("POST {p} HTTP/1.1"),
                "Content-Type: application/json".into(),
                "X-Agent: Codex".into(),
            ]
        };
        let body = br#"{"session_id":"abc","cwd":"C:/work/brim/","hook_event_name":"Notification","message":"Needs approval"}"#;
        match request(&head("/agent"), body, Some(body.len())) {
            Ok(Post::Agent(ev)) => assert_eq!(
                (
                    ev.agent.as_str(),
                    ev.project.as_str(),
                    ev.kind.as_str(),
                    ev.message.as_str()
                ),
                ("Codex", "brim", "Notification", "Needs approval")
            ),
            _ => panic!("not an agent event"),
        }
        assert!(
            request(&head("/agent"), b"{}", Some(2)).is_err(),
            "needs hook_event_name"
        );
        assert!(request(&head("/other"), body, Some(body.len())).is_err());
    }
}
