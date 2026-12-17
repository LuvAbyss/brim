//! Reading a time out of what was typed for a reminder: "20m milk",
//! "19:30 call mum", "tomorrow 9:00 stand-up", "7pm gym", "in 2 hours bins".
//! With no time it is set for an hour from now.

/// Minutes since local midnight now, and seconds since 1970 now.
pub struct Now {
    pub minute_of_day: u32,
    pub secs: u64,
}

/// The reminder's title and when it is due (seconds since 1970).
pub fn parse(text: &str, now: &Now) -> Option<(String, u64)> {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut tomorrow = false;
    let mut at: Option<u32> = None; // minute of day
    let mut after: Option<u64> = None; // seconds from now
    // Leading words that say when, in any order: "tomorrow", "in", a span, a clock time.
    loop {
        let Some(w) = words.first().map(|w| w.to_ascii_lowercase()) else {
            break;
        };
        if w == "tomorrow" || w == "tmr" {
            tomorrow = true;
        } else if w == "in" || w == "at" {
            // Only when a time follows: "in the oven" stays in the title.
            let next = words
                .get(1)
                .map(|n| n.to_ascii_lowercase())
                .unwrap_or_default();
            if span(&next, words.get(2).copied()).is_none()
                && clock(&next, words.get(2).copied()).is_none()
            {
                break;
            }
        } else if let Some(s) = span(&w, words.get(1).copied()) {
            if s.1 {
                words.remove(0); // the unit was its own word: "20 min"
            }
            after = Some(after.unwrap_or(0) + s.0);
        } else if let Some(m) = clock(&w, words.get(1).copied()) {
            if m.1 {
                words.remove(0); // "7 pm"
            }
            at = Some(m.0);
        } else {
            break;
        }
        words.remove(0);
    }
    let title = words.join(" ");
    let title = if title.is_empty() {
        "Reminder".to_string()
    } else {
        title
    };
    let today_start = now.secs - now.minute_of_day as u64 * 60 - now.secs % 60;
    let due = match (at, after) {
        (_, Some(s)) => now.secs + s + if tomorrow { 86_400 } else { 0 },
        (Some(m), None) => {
            let mut due = today_start + m as u64 * 60 + if tomorrow { 86_400 } else { 0 };
            if !tomorrow && due <= now.secs {
                due += 86_400; // that time has passed today
            }
            due
        }
        (None, None) if tomorrow => today_start + 86_400 + 9 * 3600,
        (None, None) => now.secs + 3600,
    };
    Some((title, due))
}

/// "20m", "1h30m", "90s", "2d", or "20" followed by "min" / "minutes"… as seconds,
/// and whether the unit was the next word.
fn span(w: &str, next: Option<&str>) -> Option<(u64, bool)> {
    let unit = |u: &str| -> Option<u64> {
        Some(match u {
            "s" | "sec" | "secs" | "second" | "seconds" => 1,
            "m" | "min" | "mins" | "minute" | "minutes" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
            "d" | "day" | "days" => 86_400,
            _ => return None,
        })
    };
    if w.chars().all(|c| c.is_ascii_digit()) {
        let n: u64 = w.parse().ok()?;
        return unit(&next?.to_ascii_lowercase()).map(|u| (n * u, true));
    }
    // Number-unit pairs run together: 1h30m, 1h30 (minutes implied after hours).
    let (mut total, mut num, mut unit_text, mut last_unit) =
        (0u64, String::new(), String::new(), 0u64);
    for c in w.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            if !unit_text.is_empty() {
                last_unit = unit(&unit_text)?;
                total += num.parse::<u64>().ok()? * last_unit;
                num.clear();
                unit_text.clear();
            }
            num.push(c);
        } else if c.is_ascii_alphabetic() {
            unit_text.push(c);
        } else if !num.is_empty() {
            let u = if unit_text.is_empty() {
                if last_unit == 3600 { 60 } else { return None }
            } else {
                unit(&unit_text)?
            };
            total += num.parse::<u64>().ok()? * u;
        } else {
            return None;
        }
    }
    (total > 0).then_some((total, false))
}

/// "19:30", "9:05am", "7pm", "7" + "pm" as a minute of the day, and whether
/// "am"/"pm" was the next word.
fn clock(w: &str, next: Option<&str>) -> Option<(u32, bool)> {
    let (body, mut half) = if let Some(b) = w.strip_suffix("am") {
        (b, Some(false))
    } else if let Some(b) = w.strip_suffix("pm") {
        (b, Some(true))
    } else {
        (w, None)
    };
    let mut used_next = false;
    if half.is_none() {
        match next.map(|n| n.to_ascii_lowercase()).as_deref() {
            Some("am") => (half, used_next) = (Some(false), true),
            Some("pm") => (half, used_next) = (Some(true), true),
            _ => {}
        }
    }
    let (h, m) = match body.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None if half.is_some() => (body.parse::<u32>().ok()?, 0),
        _ => return None,
    };
    let h = match half {
        Some(pm) if (1..=12).contains(&h) => h % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    (h < 24 && m < 60).then_some((h * 60 + m, used_next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        // 10:00 local; secs chosen so that midnight is a whole day.
        let now = Now {
            minute_of_day: 600,
            secs: 1_000 * 86_400 + 600 * 60,
        };
        let midnight = 1_000 * 86_400;
        assert_eq!(
            parse("20m milk", &now),
            Some(("milk".into(), now.secs + 1200))
        );
        assert_eq!(
            parse("in 20 min milk", &now),
            Some(("milk".into(), now.secs + 1200))
        );
        assert_eq!(
            parse("1h30m stretch", &now),
            Some(("stretch".into(), now.secs + 5400))
        );
        assert_eq!(
            parse("19:30 call mum", &now),
            Some(("call mum".into(), midnight + 19 * 3600 + 1800))
        );
        assert_eq!(
            parse("7pm gym", &now),
            Some(("gym".into(), midnight + 19 * 3600))
        );
        assert_eq!(
            parse("7 pm gym", &now),
            Some(("gym".into(), midnight + 19 * 3600))
        );
        assert_eq!(
            parse("9:00 stand-up", &now),
            Some(("stand-up".into(), midnight + 86_400 + 9 * 3600)),
            "past today: tomorrow"
        );
        assert_eq!(
            parse("tomorrow 9:00 stand-up", &now),
            Some(("stand-up".into(), midnight + 86_400 + 9 * 3600))
        );
        assert_eq!(
            parse("tomorrow dentist", &now),
            Some(("dentist".into(), midnight + 86_400 + 9 * 3600))
        );
        assert_eq!(
            parse("water the plants", &now),
            Some(("water the plants".into(), now.secs + 3600))
        );
        assert_eq!(
            parse("20m", &now),
            Some(("Reminder".into(), now.secs + 1200))
        );
        assert_eq!(
            parse("2 cats", &now),
            Some(("2 cats".into(), now.secs + 3600)),
            "a bare number isn't a time"
        );
        assert_eq!(
            parse("in the oven", &now),
            Some(("in the oven".into(), now.secs + 3600))
        );
        assert_eq!(parse("  ", &now), None);
    }
}
