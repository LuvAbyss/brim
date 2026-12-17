//! Coding agents on the island: sessions reported through hooks to the local
//! endpoint (/agent), and connecting Claude Code by adding those hooks to its
//! settings file.

use std::path::PathBuf;
use std::time::Instant;

use serde_json::{Value, json};

use crate::hook::AgentEvent;

#[derive(Clone, Debug)]
pub struct Session {
    pub agent: String,
    pub id: String,
    pub project: String,
    /// Working on a turn since then; None while it waits for you.
    pub working: Option<Instant>,
    /// It asked for you (a permission or a question) and hasn't moved on since.
    pub needs_you: bool,
    /// The last hook heard from it.
    pub heard: Instant,
}

impl Session {
    /// Worth showing: busy or waiting, and heard from lately (an agent that crashed sends no Stop).
    pub fn active(&self) -> bool {
        (self.working.is_some() || self.needs_you)
            && self.heard.elapsed() < std::time::Duration::from_secs(20 * 60)
    }
}

/// What a hook event means for the island.
#[derive(Debug, PartialEq)]
pub enum News {
    None,
    NeedsYou(String),
    Finished,
}

/// Apply one hook call to the session list.
pub fn apply(sessions: &mut Vec<Session>, ev: &AgentEvent) -> News {
    if ev.kind == "SessionEnd" {
        sessions.retain(|s| !(s.id == ev.session && s.agent == ev.agent));
        return News::None;
    }
    let i = match sessions
        .iter()
        .position(|s| s.id == ev.session && s.agent == ev.agent)
    {
        Some(i) => i,
        None => {
            sessions.push(Session {
                agent: ev.agent.clone(),
                id: ev.session.clone(),
                project: ev.project.clone(),
                working: None,
                needs_you: false,
                heard: Instant::now(),
            });
            sessions.len() - 1
        }
    };
    let s = &mut sessions[i];
    s.heard = Instant::now();
    if !ev.project.is_empty() {
        s.project = ev.project.clone();
    }
    match ev.kind.as_str() {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "SubagentStart" => {
            s.working.get_or_insert_with(Instant::now);
            s.needs_you = false;
            News::None
        }
        "Notification" => {
            s.needs_you = true;
            News::NeedsYou(if ev.message.is_empty() {
                "Waiting for you".into()
            } else {
                ev.message.clone()
            })
        }
        "Stop" => {
            let was = s.working.take().is_some();
            s.needs_you = false;
            if was { News::Finished } else { News::None }
        }
        _ => News::None,
    }
}

/// The hook events Brim listens to.
const EVENTS: [&str; 6] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "Notification",
    "Stop",
    "SessionEnd",
];

fn claude_settings() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("USERPROFILE")?)
            .join(".claude")
            .join("settings.json"),
    )
}

/// The command each hook runs: hand the hook's input (on stdin) to Brim. curl comes
/// with Windows; -m 2 so a closed Brim never holds Claude Code up.
fn command(port: u16) -> String {
    format!(
        "curl -s -m 2 -X POST http://127.0.0.1:{port}/agent -H \"Content-Type: application/json\" --data-binary @-"
    )
}

fn ours(hook: &Value) -> bool {
    hook["command"]
        .as_str()
        .is_some_and(|c| c.contains("127.0.0.1:") && c.contains("/agent"))
}

/// Are Brim's hooks in Claude Code's settings?
pub fn claude_connected() -> bool {
    claude_settings()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|v| has_ours(&v))
}

fn has_ours(v: &Value) -> bool {
    v["hooks"].as_object().is_some_and(|h| {
        h.values()
            .flat_map(|groups| groups.as_array().into_iter().flatten())
            .any(|g| g["hooks"].as_array().is_some_and(|hs| hs.iter().any(ours)))
    })
}

/// Add Brim's hooks to `settings` (Claude Code's settings.json), or take them out,
/// leaving every other setting and hook as it was.
pub fn with_hooks(mut settings: Value, port: u16, on: bool) -> Value {
    if !settings.is_object() {
        settings = json!({});
    }
    let hooks = settings
        .as_object_mut()
        .unwrap()
        .entry("hooks")
        .or_insert_with(|| json!({}));
    if !hooks.is_object() {
        *hooks = json!({});
    }
    let hooks = hooks.as_object_mut().unwrap();
    for event in EVENTS {
        let groups = hooks.entry(event).or_insert_with(|| json!([]));
        let Some(list) = groups.as_array_mut() else {
            continue;
        };
        // Take ours out (an old port too), then put one back when connecting.
        for g in list.iter_mut() {
            if let Some(hs) = g["hooks"].as_array_mut() {
                hs.retain(|h| !ours(h));
            }
        }
        list.retain(|g| g["hooks"].as_array().is_none_or(|hs| !hs.is_empty()));
        if on {
            list.push(json!({ "hooks": [{ "type": "command", "command": command(port) }] }));
        }
    }
    hooks.retain(|_, groups| groups.as_array().is_none_or(|l| !l.is_empty()));
    settings
}

/// Connect or disconnect Claude Code. A copy of its settings is kept beside them first.
pub fn set_claude(port: u16, on: bool) -> Result<(), String> {
    let path = claude_settings().ok_or("Can't find your user folder")?;
    let old = std::fs::read(&path).ok();
    let settings: Value = match &old {
        Some(b) => serde_json::from_slice(b)
            .map_err(|_| "Claude Code's settings.json isn't valid JSON; fix it first")?,
        None => json!({}),
    };
    if let Some(b) = &old {
        std::fs::write(path.with_extension("json.brim-backup"), b).map_err(|e| e.to_string())?;
    } else {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    }
    let new = with_hooks(settings, port, on);
    std::fs::write(&path, serde_json::to_vec_pretty(&new).unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str) -> AgentEvent {
        AgentEvent {
            agent: "Claude Code".into(),
            session: "s1".into(),
            project: "brim".into(),
            kind: kind.into(),
            message: String::new(),
        }
    }

    #[test]
    fn follows_a_session() {
        let mut list = Vec::new();
        assert_eq!(apply(&mut list, &ev("UserPromptSubmit")), News::None);
        assert!(list[0].working.is_some());
        assert_eq!(
            apply(&mut list, &ev("Notification")),
            News::NeedsYou("Waiting for you".into())
        );
        assert_eq!(apply(&mut list, &ev("Stop")), News::Finished);
        assert_eq!(apply(&mut list, &ev("Stop")), News::None, "only once");
        apply(&mut list, &ev("SessionEnd"));
        assert!(list.is_empty());
    }

    #[test]
    fn hooks_merge_and_come_out_cleanly() {
        let mine = json!({ "model": "opus", "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }] } });
        let on = with_hooks(mine.clone(), 47823, true);
        assert!(has_ours(&on));
        assert_eq!(on["model"], "opus");
        assert_eq!(
            on["hooks"]["Stop"].as_array().unwrap().len(),
            2,
            "the user's own Stop hook stays"
        );
        let again = with_hooks(on.clone(), 47900, true);
        assert_eq!(
            again["hooks"]["Stop"].as_array().unwrap().len(),
            2,
            "no duplicates on reconnect"
        );
        assert_eq!(
            with_hooks(again, 47900, false),
            mine,
            "disconnect leaves the file as it was"
        );
    }
}
