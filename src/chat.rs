//! Stream chat from Twitch, read only and without signing in (Twitch's anonymous
//! "justinfan" login over its IRC gateway). New messages show on the island.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub name: String,
    /// The colour the person picked on Twitch, if any.
    pub color: Option<[u8; 3]>,
    pub text: String,
}

#[derive(Default)]
pub struct Chat {
    /// The channel being read ("" when off), and the newest messages with when they came.
    pub channel: String,
    pub recent: VecDeque<(Message, Instant)>,
    pub error: Option<String>,
}

/// Keep reading `channel` (a name or a twitch.tv link) until it changes. One thread per channel.
pub fn follow(chat: Arc<Mutex<Chat>>, channel: String, ctx: egui::Context) {
    std::thread::spawn(move || {
        let still = |c: &Arc<Mutex<Chat>>| c.lock().unwrap().channel == channel;
        while still(&chat) {
            let r = read(&chat, &channel, &ctx, &still);
            if let Err(e) = r {
                chat.lock().unwrap().error = Some(e);
            }
            std::thread::sleep(Duration::from_secs(5)); // then reconnect
        }
    });
}

fn read(
    chat: &Arc<Mutex<Chat>>,
    channel: &str,
    ctx: &egui::Context,
    still: &dyn Fn(&Arc<Mutex<Chat>>) -> bool,
) -> Result<(), String> {
    let name = channel_name(channel).ok_or("That doesn't look like a Twitch channel")?;
    let mut s = TcpStream::connect("irc.chat.twitch.tv:6667")
        .map_err(|e| crate::i18n::trf("Can't reach Twitch: {}", &[&(e)]))?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok();
    write!(
        s,
        "CAP REQ :twitch.tv/tags\r\nPASS SCHMOOPIIE\r\nNICK justinfan{}\r\nJOIN #{name}\r\n",
        10_000 + std::process::id() % 80_000
    )
    .map_err(|e| e.to_string())?;
    chat.lock().unwrap().error = None;
    let mut lines = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
    let mut line = String::new();
    while still(chat) {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) => return Err("Twitch closed the chat".into()),
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e.to_string()),
        }
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix("PING") {
            let _ = write!(s, "PONG{rest}\r\n");
        } else if let Some(m) = parse(l) {
            let mut c = chat.lock().unwrap();
            c.recent.push_back((m, Instant::now()));
            while c.recent.len() > 50 {
                c.recent.pop_front();
            }
            ctx.request_repaint();
        }
    }
    Ok(())
}

/// "Name", "#name" or "https://www.twitch.tv/name" → "name".
pub fn channel_name(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches('/');
    let t = t
        .rsplit('/')
        .next()
        .unwrap_or(t)
        .trim_start_matches('#')
        .to_ascii_lowercase();
    (!t.is_empty() && t.len() <= 25 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then_some(t)
}

/// One chat line: "@color=#FF0000;display-name=Ann;… :ann!ann@ann.tmi.twitch.tv PRIVMSG #chan :hi".
pub fn parse(line: &str) -> Option<Message> {
    let (tags, rest) = match line.strip_prefix('@') {
        Some(l) => l.split_once(' ')?,
        None => ("", line),
    };
    let rest = rest.strip_prefix(':')?;
    let (prefix, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix("PRIVMSG ")?;
    let (_, text) = rest.split_once(" :")?;
    let tag = |k: &str| {
        tags.split(';')
            .find_map(|t| t.strip_prefix(k)?.strip_prefix('='))
            .filter(|v| !v.is_empty())
    };
    let name = tag("display-name")
        .map(str::to_string)
        .unwrap_or_else(|| prefix.split('!').next().unwrap_or(prefix).to_string());
    let color = tag("color").and_then(|c| {
        let v = u32::from_str_radix(c.strip_prefix('#')?, 16).ok()?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    });
    // "/me" messages arrive wrapped in CTCP ACTION.
    let text = text
        .strip_prefix("\u{1}ACTION ")
        .map_or(text, |t| t.trim_end_matches('\u{1}'));
    Some(Message {
        name,
        color,
        text: text.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_chat_lines() {
        let m = parse("@badge-info=;color=#1E90FF;display-name=Ann_B;emotes= :ann_b!ann_b@ann_b.tmi.twitch.tv PRIVMSG #chan :hello there").unwrap();
        assert_eq!(
            m,
            Message {
                name: "Ann_B".into(),
                color: Some([0x1E, 0x90, 0xFF]),
                text: "hello there".into()
            }
        );
        let plain =
            parse(":bob!bob@bob.tmi.twitch.tv PRIVMSG #chan :\u{1}ACTION waves\u{1}").unwrap();
        assert_eq!(
            (plain.name.as_str(), plain.color, plain.text.as_str()),
            ("bob", None, "waves")
        );
        assert!(parse(":tmi.twitch.tv 001 justinfan1 :Welcome").is_none());
        assert_eq!(
            channel_name("https://www.twitch.tv/Some_Streamer/"),
            Some("some_streamer".into())
        );
        assert_eq!(channel_name("#abc"), Some("abc".into()));
        assert_eq!(channel_name("not a channel!"), None);
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "uses the network"]
    fn joins_anonymously() {
        use std::io::{BufRead, BufReader, Write};
        let mut s = std::net::TcpStream::connect("irc.chat.twitch.tv:6667").unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        write!(
            s,
            "CAP REQ :twitch.tv/tags\r\nPASS SCHMOOPIIE\r\nNICK justinfan54321\r\nJOIN #twitch\r\n"
        )
        .unwrap();
        let lines: Vec<String> = BufReader::new(s)
            .lines()
            .take(12)
            .map_while(Result::ok)
            .collect();
        eprintln!(
            "{}",
            lines
                .iter()
                .map(|l| l.chars().take(80).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains(" 366 ") || l.contains("ROOMSTATE")),
            "joined"
        );
    }
}
