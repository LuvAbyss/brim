//! Reading a calendar feed (.ics, the "secret address" Google, Outlook and
//! iCloud give out) for the Up next widget.

/// One event: its start as (year, month, day, minute of day) in this PC's time,
/// None for the minute when it lasts all day; and its title.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub start: (i32, u32, u32, Option<u32>),
    /// When it ends, the same way; None when the feed doesn't say.
    pub end: Option<(i32, u32, u32, Option<u32>)>,
    pub title: String,
}

impl Event {
    /// Minutes until it ends, when it is going on at this moment (`now` as
    /// (year, month, day, minute of day)). All-day events don't count.
    pub fn minutes_left(&self, now: (i32, u32, u32, u32)) -> Option<u32> {
        let at = |d: (i32, u32, u32, Option<u32>)| {
            Some(crate::tabs::widgets::days_from_civil(d.0, d.1, d.2) * 1440 + d.3? as i64)
        };
        let (start, end) = (at(self.start)?, at(self.end?)?);
        let now = crate::tabs::widgets::days_from_civil(now.0, now.1, now.2) * 1440 + now.3 as i64;
        (start <= now && now < end).then(|| (end - now) as u32)
    }
}

/// One VEVENT as read, before repeats are expanded.
#[derive(Default)]
struct Raw {
    start: Option<(i32, u32, u32, Option<u32>)>,
    end: Option<(i32, u32, u32, Option<u32>)>,
    title: String,
    uid: String,
    rule: String,
    /// Days (since 1970) a repeat is skipped (EXDATE).
    skip: Vec<i64>,
    /// The day of the repeat this one replaces (RECURRENCE-ID).
    replaces: Option<i64>,
}

/// Every event in the feed; a repeating one (RRULE) once for each time it falls
/// on yesterday, `today` or tomorrow. `utc_offset` is this PC's minutes east of
/// UTC, for times given in UTC ("…Z"); other times are taken as local.
pub fn parse(text: &str, utc_offset: i64, today: (i32, u32, u32)) -> Vec<Event> {
    // Long lines are folded onto following lines that start with a space or tab.
    let unfolded = text
        .replace("\r\n ", "")
        .replace("\r\n\t", "")
        .replace("\n ", "")
        .replace("\n\t", "");
    let day = |d: (i32, u32, u32, Option<u32>)| days(d.0, d.1, d.2);
    let mut raws = Vec::new();
    let mut cur: Option<Raw> = None;
    for line in unfolded.lines() {
        let line = line.trim_end_matches('\r');
        match line {
            "BEGIN:VEVENT" => cur = Some(Raw::default()),
            "END:VEVENT" => raws.extend(cur.take()),
            _ => {
                let (Some(r), Some((name, value))) = (cur.as_mut(), line.split_once(':')) else {
                    continue;
                };
                let all = || {
                    value
                        .split(',')
                        .filter_map(|v| when(v, utc_offset))
                        .map(day)
                };
                match name.split(';').next().unwrap_or(name) {
                    "DTSTART" => r.start = when(value, utc_offset),
                    "DTEND" => r.end = when(value, utc_offset),
                    "UID" => r.uid = value.into(),
                    "RRULE" => r.rule = value.into(),
                    "EXDATE" => r.skip.extend(all()),
                    "RECURRENCE-ID" => r.replaces = all().next(),
                    "SUMMARY" => {
                        r.title = value
                            .replace(r"\,", ",")
                            .replace(r"\;", ";")
                            .replace(r"\n", " ")
                            .replace(r"\\", r"\")
                    }
                    _ => {}
                }
            }
        }
    }
    // Repeats that were moved or changed come as their own VEVENT.
    let moved: Vec<(String, i64)> = raws
        .iter()
        .filter_map(|r| Some((r.uid.clone(), r.replaces?)))
        .collect();
    let today = days(today.0, today.1, today.2);
    let mut out = Vec::new();
    for r in raws {
        let Some(start) = r.start else { continue };
        let title = if r.title.is_empty() {
            "Busy".to_string()
        } else {
            r.title
        };
        if r.rule.is_empty() {
            out.push(Event {
                start,
                end: r.end,
                title,
            });
            continue;
        }
        let base = day(start);
        for d in repeats(&r.rule, base, today - 1, today + 1, utc_offset) {
            if r.skip.contains(&d) || moved.contains(&(r.uid.clone(), d)) {
                continue;
            }
            let at = |e: (i32, u32, u32, Option<u32>)| {
                let (y, m, dd) = crate::tabs::widgets::civil_from_days(day(e) + d - base);
                (y, m, dd, e.3)
            };
            out.push(Event {
                start: at(start),
                end: r.end.map(at),
                title: title.clone(),
            });
        }
    }
    out
}

fn days(y: i32, m: u32, d: u32) -> i64 {
    crate::tabs::widgets::days_from_civil(y, m, d)
}

/// The days in `lo..=hi` on which a repeat that first falls on `base` happens.
/// shortcut: rules are read on local days, and BYSETPOS, BYWEEKNO, BYYEARDAY and
/// WKST other than Monday are ignored; enough for what calendar apps make.
fn repeats(rule: &str, base: i64, lo: i64, hi: i64, utc_offset: i64) -> Vec<i64> {
    let part = |k: &str| {
        rule.split(';')
            .find_map(|p| p.strip_prefix(k)?.strip_prefix('='))
    };
    let list = |k: &str| -> Vec<&str> { part(k).map_or(vec![], |v| v.split(',').collect()) };
    let freq = part("FREQ").unwrap_or("");
    let every = part("INTERVAL")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let count = part("COUNT").and_then(|v| v.parse::<usize>().ok());
    let until = part("UNTIL")
        .and_then(|v| when(v, utc_offset))
        .map(|u| days(u.0, u.1, u.2));
    let (by_day, by_month_day, by_month) = (list("BYDAY"), list("BYMONTHDAY"), list("BYMONTH"));
    let weekday = |x: i64| (x + 3).rem_euclid(7); // Monday 0; 1970-01-01 was a Thursday.
    let (base_y, base_m, base_d) = crate::tabs::widgets::civil_from_days(base);
    let hits = |x: i64| -> bool {
        let (y, m, d) = crate::tabs::widgets::civil_from_days(x);
        let months = |y: i32, m: u32| y as i64 * 12 + m as i64;
        let in_period = match freq {
            "DAILY" => (x - base) % every == 0,
            "WEEKLY" => ((x + 3).div_euclid(7) - (base + 3).div_euclid(7)) % every == 0,
            "MONTHLY" => (months(y, m) - months(base_y, base_m)) % every == 0,
            "YEARLY" => (y - base_y) as i64 % every == 0,
            _ => return false,
        };
        let month_len = days(y + (m == 12) as i32, m % 12 + 1, 1) - days(y, m, 1);
        let names = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
        let on_day = if !by_day.is_empty() {
            by_day.iter().any(|b| {
                let (n, name) = b.split_at(b.len().saturating_sub(2));
                if names.get(weekday(x) as usize) != Some(&name) {
                    return false;
                }
                // "2TU" is the second Tuesday of the month, "-1FR" the last Friday.
                match n.parse::<i64>() {
                    Ok(n) if n > 0 => (d as i64 - 1) / 7 + 1 == n,
                    Ok(n) if n < 0 => (month_len - d as i64) / 7 + 1 == -n,
                    _ => true,
                }
            })
        } else if !by_month_day.is_empty() {
            by_month_day
                .iter()
                .filter_map(|v| v.parse::<i64>().ok())
                .any(|n| n == d as i64 || n < 0 && month_len + 1 + n == d as i64)
        } else {
            match freq {
                "DAILY" => true,
                "WEEKLY" => weekday(x) == weekday(base),
                "MONTHLY" => d == base_d,
                _ => (m, d) == (base_m, base_d),
            }
        };
        let in_month = by_month.is_empty() || by_month.iter().any(|v| v.parse() == Ok(m));
        in_period && on_day && in_month
    };
    let last = hi.min(until.unwrap_or(hi));
    let mut out = Vec::new();
    let mut seen = 0;
    // The first time always counts, even when the rule wouldn't pick its day.
    // Walk from the first day only when COUNT needs the tally; at most 40 years.
    let from = if count.is_some() { base } else { lo.max(base) };
    for x in from.max(last - 40 * 366)..=last {
        if x == base || x > base && hits(x) {
            seen += 1;
            if count.is_some_and(|c| seen > c) {
                break;
            }
            if x >= lo {
                out.push(x);
            }
        }
    }
    out
}

/// "20261206", "20261206T093000", "20261206T093000Z".
fn when(v: &str, utc_offset: i64) -> Option<(i32, u32, u32, Option<u32>)> {
    let num = |a: usize, b: usize| v.get(a..b)?.parse::<u32>().ok();
    let (y, m, d) = (num(0, 4)? as i32, num(4, 6)?, num(6, 8)?);
    if v.len() < 15 {
        return Some((y, m, d, None));
    }
    let minute = num(9, 11)? * 60 + num(11, 13)?;
    if !v.ends_with('Z') {
        return Some((y, m, d, Some(minute)));
    }
    // UTC: move to local, across midnight if need be.
    let days = crate::tabs::widgets::days_from_civil(y, m, d);
    let total = days * 1440 + minute as i64 + utc_offset;
    let (day, min) = (total.div_euclid(1440), total.rem_euclid(1440) as u32);
    let (y, m, d) = crate::tabs::widgets::civil_from_days(day);
    Some((y, m, d, Some(min)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events() {
        let feed = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261206T233000Z\r\nSUMMARY:Call with\r\n  the team\\, late\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261207\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;TZID=Asia/Ho_Chi_Minh:20261207T090000\r\nDTEND;TZID=Asia/Ho_Chi_Minh:20261207T100000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let ev = parse(feed, 7 * 60, (2026, 12, 7));
        assert_eq!(
            ev[0],
            Event {
                start: (2026, 12, 7, Some(6 * 60 + 30)),
                end: None,
                title: "Call with the team, late".into()
            },
            "UTC moves to the next local day"
        );
        assert_eq!(ev[1].start, (2026, 12, 7, None));
        assert_eq!(
            ev[2],
            Event {
                start: (2026, 12, 7, Some(540)),
                end: Some((2026, 12, 7, Some(600))),
                title: "Busy".into()
            }
        );
        assert_eq!(ev[2].minutes_left((2026, 12, 7, 9 * 60 + 45)), Some(15));
        assert_eq!(ev[2].minutes_left((2026, 12, 7, 10 * 60)), None, "over");
        assert_eq!(
            ev[1].minutes_left((2026, 12, 7, 600)),
            None,
            "all day doesn't count"
        );
        assert_eq!(
            crate::tabs::widgets::civil_from_days(crate::tabs::widgets::days_from_civil(
                2024, 2, 29
            )),
            (2024, 2, 29)
        );
    }

    #[test]
    fn expands_repeats() {
        let ev = |start: &str, rest: &str| {
            format!("BEGIN:VEVENT\nDTSTART:{start}\n{rest}\nEND:VEVENT\n")
        };
        let feed = [
            ev(
                "20261102T090000",
                "DTEND:20261102T100000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE\nSUMMARY:Standup",
            ),
            ev(
                "20260105",
                "RRULE:FREQ=MONTHLY;BYDAY=1MO\nSUMMARY:First Monday",
            ),
            ev("20261205", "RRULE:FREQ=DAILY;COUNT=3\nSUMMARY:Three days"),
            ev(
                "20261201",
                "RRULE:FREQ=DAILY;UNTIL=20261206\nSUMMARY:Until Sunday",
            ),
            ev(
                "20261201T120000",
                "UID:c\nRRULE:FREQ=DAILY\nEXDATE:20261206T120000\nSUMMARY:Lunch",
            ),
            ev(
                "20261207T150000",
                "UID:c\nRECURRENCE-ID:20261207T120000\nSUMMARY:Late lunch",
            ),
            ev("20201207", "RRULE:FREQ=YEARLY\nSUMMARY:Birthday"),
            ev(
                "20261101T230000",
                "DTEND:20261102T010000\nRRULE:FREQ=DAILY\nSUMMARY:Night",
            ),
            ev(
                "20261110",
                "RRULE:FREQ=WEEKLY;INTERVAL=2\nSUMMARY:Other Tuesday",
            ),
        ]
        .concat();
        // 2026-12-07 is a Monday; repeats show on the 6th, 7th and 8th.
        let ev = parse(&feed, 0, (2026, 12, 7));
        let on = |title: &str| -> Vec<(u32, Option<u32>)> {
            ev.iter()
                .filter(|e| e.title == title)
                .map(|e| (e.start.2, e.start.3))
                .collect()
        };
        assert_eq!(on("Standup"), [(7, Some(540))]);
        let standup = ev.iter().find(|e| e.title == "Standup").unwrap();
        assert_eq!(standup.end, Some((2026, 12, 7, Some(600))));
        assert_eq!(on("First Monday"), [(7, None)]);
        assert_eq!(on("Three days"), [(6, None), (7, None)]);
        assert_eq!(on("Until Sunday"), [(6, None)]);
        assert_eq!(on("Lunch"), [(8, Some(720))], "skipped and moved");
        assert_eq!(on("Late lunch"), [(7, Some(900))]);
        assert_eq!(on("Birthday"), [(7, None)]);
        assert_eq!(on("Night").len(), 3);
        let night = ev.iter().filter(|e| e.title == "Night");
        assert_eq!(
            night
                .filter_map(|e| e.minutes_left((2026, 12, 8, 30)))
                .collect::<Vec<_>>(),
            [30],
            "last night's one is still on"
        );
        assert_eq!(on("Other Tuesday"), [(8, None)], "Nov 10, 24, Dec 8");
    }
}
