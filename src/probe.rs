//! Background readings for the Ping, Website check and Air quality widgets. One
//! thread, started the first time one of those tiles is shown; each reading is
//! taken only while its tile has been on screen in the last minute.

use std::collections::VecDeque;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// What the tiles show, and what they ask for.
#[derive(Default)]
pub struct Probe {
    /// Round trips to the internet in ms, newest last; None for a miss.
    pub pings: VecDeque<Option<u32>>,
    /// What to ping: a name or address, optionally with :port. Empty is Cloudflare.
    pub ping_to: String,
    /// The sites to check (comma separated), and each one's last answer.
    pub site: String,
    pub site_state: Option<(String, Vec<SiteState>)>,
    /// Where to read the air, and the last reading: European AQI, PM2.5 µg/m³.
    pub air_at: Option<(f64, f64)>,
    pub air: Option<((f64, f64), Result<(u32, f32), String>)>,
    /// When each tile was last shown: ping, site, air.
    pub wanted: [Option<Instant>; 6],
    /// Ticker symbols as typed ("AAPL, BTC, EURUSD"), and their last prices.
    pub symbols: Vec<String>,
    pub prices: Option<(Vec<String>, Result<Vec<Price>, String>)>,
    /// The calendar feed's address, and its events.
    pub calendar: String,
    pub events: Option<(String, Result<Vec<crate::ics::Event>, String>)>,
    /// Currency pairs to price, like "USD/EUR", and the last rates for one unit.
    pub pairs: Vec<String>,
    pub rates: Option<(String, Result<Vec<(String, f64)>, String>)>,
    /// Price alerts that went off and haven't been shown yet.
    pub alerts: Vec<String>,
}

/// A site's host, and its HTTP status and ms, or why it failed.
pub type SiteState = (String, Result<(u16, u32), String>);

/// "https://example.com/" → "example.com".
pub fn host_of(site: &str) -> String {
    site.split("://")
        .last()
        .unwrap_or(site)
        .trim_end_matches('/')
        .to_string()
}

pub static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

/// Use the readings, starting the worker the first time. `want` marks the tile shown.
pub fn with<R>(want: usize, ctx: &eframe::egui::Context, f: impl FnOnce(&mut Probe) -> R) -> R {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let ctx = ctx.clone();
        std::thread::spawn(move || run(ctx));
    });
    let mut g = PROBE.lock().unwrap();
    let p = g.get_or_insert_with(Probe::default);
    p.wanted[want] = Some(Instant::now());
    f(p)
}

fn wanted(i: usize) -> bool {
    PROBE
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|p| p.wanted[i])
        .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
}

fn run(ctx: eframe::egui::Context) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .http_status_as_error(false)
        .build()
        .into();
    let (mut ping_at, mut site_at, mut air_at, mut rates_at, mut cal_at, mut prices_at) = (
        None::<Instant>,
        None::<Instant>,
        None::<Instant>,
        None::<Instant>,
        None::<Instant>,
        None::<Instant>,
    );
    let due = |at: Option<Instant>, every: u64| {
        at.is_none_or(|t| t.elapsed() >= Duration::from_secs(every))
    };
    loop {
        if wanted(0) && due(ping_at, 5) {
            ping_at = Some(Instant::now());
            let target = PROBE
                .lock()
                .unwrap()
                .as_ref()
                .map(|p| p.ping_to.clone())
                .unwrap_or_default();
            let ms = ping(&target);
            let mut g = PROBE.lock().unwrap();
            let p = g.get_or_insert_with(Probe::default);
            p.pings.push_back(ms);
            while p.pings.len() > 24 {
                p.pings.pop_front();
            }
            ctx.request_repaint();
        }
        let site = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.site.trim().to_string())
            .unwrap_or_default();
        let site_changed = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.site_state.as_ref().is_none_or(|s| s.0 != site));
        if wanted(1) && !site.is_empty() && (site_changed || due(site_at, 60)) {
            site_at = Some(Instant::now());
            let r: Vec<SiteState> = site
                .split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .take(3)
                .map(|one| {
                    let url = if one.contains("://") {
                        one.to_string()
                    } else {
                        format!("https://{one}")
                    };
                    let t = Instant::now();
                    let r = agent
                        .head(&url)
                        .call()
                        .map(|resp| (resp.status().as_u16(), t.elapsed().as_millis() as u32))
                        .map_err(|e| short(&e.to_string()));
                    (host_of(one), r)
                })
                .collect();
            PROBE
                .lock()
                .unwrap()
                .get_or_insert_with(Probe::default)
                .site_state = Some((site, r));
            ctx.request_repaint();
        }
        let at = PROBE.lock().unwrap().as_ref().and_then(|p| p.air_at);
        let air_moved = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.air.as_ref().map(|a| a.0) != at);
        if let Some((lat, lon)) = at
            && wanted(2)
            && (air_moved || due(air_at, 1800))
        {
            air_at = Some(Instant::now());
            let r = air(&agent, lat, lon);
            PROBE.lock().unwrap().get_or_insert_with(Probe::default).air = Some(((lat, lon), r));
            ctx.request_repaint();
        }
        let pairs = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.pairs.join(","))
            .unwrap_or_default();
        let pairs_moved = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.rates.as_ref().is_none_or(|r| r.0 != pairs));
        if wanted(3) && !pairs.is_empty() && (pairs_moved || due(rates_at, 3600)) {
            rates_at = Some(Instant::now());
            let r = rates(&agent, &pairs);
            PROBE
                .lock()
                .unwrap()
                .get_or_insert_with(Probe::default)
                .rates = Some((pairs, r));
            ctx.request_repaint();
        }
        let cal = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.calendar.trim().to_string())
            .unwrap_or_default();
        let cal_moved = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.events.as_ref().is_none_or(|e| e.0 != cal));
        if wanted(4) && !cal.is_empty() && (cal_moved || due(cal_at, 900)) {
            cal_at = Some(Instant::now());
            let url = cal.replacen("webcal://", "https://", 1);
            let r = fetch_text(&agent, &url).map(|text| {
                let t = crate::sys::local_time();
                let today = (t.wYear as i32, t.wMonth as u32, t.wDay as u32);
                crate::ics::parse(&text, crate::tabs::tiles::utc_offset_minutes(), today)
            });
            PROBE
                .lock()
                .unwrap()
                .get_or_insert_with(Probe::default)
                .events = Some((cal, r));
            ctx.request_repaint();
        }
        let symbols = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.symbols.clone())
            .unwrap_or_default();
        let symbols_moved = PROBE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.prices.as_ref().is_none_or(|x| x.0 != symbols));
        if wanted(5) && !symbols.is_empty() && (symbols_moved || due(prices_at, 120)) {
            prices_at = Some(Instant::now());
            let r: Result<Vec<Price>, String> = symbols.iter().map(|s| price(&agent, s)).collect();
            let mut g = PROBE.lock().unwrap();
            let p = g.get_or_insert_with(Probe::default);
            if let (Some((was, Ok(old))), Ok(new)) = (&p.prices, &r)
                && *was == symbols
            {
                let said = symbols.iter().zip(old.iter().zip(new));
                let said: Vec<String> = said
                    .filter_map(|(s, (o, n))| crossed(s, o.price, n.price))
                    .collect();
                p.alerts.extend(said);
            }
            p.prices = Some((symbols, r));
            drop(g);
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Time to open a connection to a well-known server, in ms. Ping proper (ICMP)
/// needs no admin rights on Windows either, but a TCP handshake is as telling.
fn ping(target: &str) -> Option<u32> {
    // "host" or "host:port"; a game server usually gives its own port.
    let target = if target.trim().is_empty() {
        "one.one.one.one"
    } else {
        target.trim()
    };
    let addr = if target.contains(':') {
        target.to_socket_addrs()
    } else {
        (target, 443).to_socket_addrs()
    }
    .ok()?
    .next()?;
    let t = Instant::now();
    TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
    Some(t.elapsed().as_millis() as u32)
}

fn air(agent: &ureq::Agent, lat: f64, lon: f64) -> Result<(u32, f32), String> {
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.3}&longitude={lon:.3}&current=us_aqi,pm2_5"
    );
    let v: serde_json::Value = agent
        .get(&url)
        .call()
        .map_err(|e| short(&e.to_string()))?
        .body_mut()
        .read_json()
        .map_err(|e| short(&e.to_string()))?;
    let cur = &v["current"];
    let aqi = cur["us_aqi"].as_f64().ok_or("No reading here")?;
    Ok((
        aqi.round() as u32,
        cur["pm2_5"].as_f64().unwrap_or(0.0) as f32,
    ))
}

/// "USD/EUR,EUR/VND" → the price of one of the first in the second, for each pair.
/// open.er-api.com: free, no key, updated daily, 160 currencies.
fn rates(agent: &ureq::Agent, pairs: &str) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    let mut books: Vec<(String, serde_json::Value)> = Vec::new();
    for pair in pairs.split(',') {
        let Some((from, to)) = pair.split_once('/') else {
            continue;
        };
        if !books.iter().any(|b| b.0 == from) {
            let url = format!("https://open.er-api.com/v6/latest/{from}");
            let v: serde_json::Value = agent
                .get(&url)
                .call()
                .map_err(|e| short(&e.to_string()))?
                .body_mut()
                .read_json()
                .map_err(|e| short(&e.to_string()))?;
            books.push((from.to_string(), v));
        }
        let book = &books.iter().find(|b| b.0 == from).unwrap().1;
        let rate = book["rates"][to]
            .as_f64()
            .ok_or_else(|| crate::i18n::trf("No rate for {}", &[&(to)]))?;
        out.push((pair.to_string(), rate));
    }
    Ok(out)
}

/// "usd eur, eur-vnd" → ["USD/EUR", "EUR/VND"]: three-letter codes in pairs.
pub fn parse_pairs(text: &str) -> Vec<String> {
    text.split([',', ';'])
        .filter_map(|p| {
            let codes: Vec<String> = p
                .split(|c: char| !c.is_ascii_alphabetic())
                .filter(|c| c.len() == 3)
                .map(|c| c.to_ascii_uppercase())
                .collect();
            (codes.len() == 2).then(|| format!("{}/{}", codes[0], codes[1]))
        })
        .take(3)
        .collect()
}

/// A text body up to 8 MB, or why not.
fn fetch_text(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut resp = agent.get(url).call().map_err(|e| short(&e.to_string()))?;
    if !resp.status().is_success() {
        return Err(crate::i18n::trf(
            "The feed answered {}",
            &[&(resp.status().as_u16())],
        ));
    }
    resp.body_mut()
        .with_config()
        .limit(8 << 20)
        .read_to_string()
        .map_err(|e| short(&e.to_string()))
}

#[derive(Clone, Debug)]
pub struct Price {
    pub symbol: String,
    pub price: f64,
    /// Change since the last close, in percent.
    pub change: f64,
}

/// Yahoo's name for what was typed: BTC → BTC-USD, EURUSD → EURUSD=X; stocks and
/// indices (^GSPC) as they are.
pub fn yahoo_symbol(s: &str) -> String {
    let s = s.trim().to_ascii_uppercase();
    const COINS: [&str; 8] = ["BTC", "ETH", "SOL", "XRP", "DOGE", "ADA", "BNB", "LTC"];
    const MONEY: [&str; 10] = [
        "USD", "EUR", "GBP", "JPY", "CHF", "AUD", "CAD", "CNY", "VND", "NZD",
    ];
    if COINS.contains(&s.as_str()) {
        format!("{s}-USD")
    } else if s.len() == 6 && MONEY.contains(&&s[..3]) && MONEY.contains(&&s[3..]) {
        format!("{s}=X")
    } else {
        s
    }
}

/// Symbols typed with commas or spaces, up to three, each once. One may carry
/// an alert, like "BTC>70000".
pub fn parse_symbols(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in text
        .split([',', ' ', ';'])
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty() && s.len() <= 24)
    {
        if !out.iter().any(|o| alert(o).0 == alert(&s).0) && out.len() < 3 {
            out.push(s);
        }
    }
    out
}

/// "BTC>70000" → ("BTC", Some((true, 70000.0))): the symbol, and whether to
/// say so when it goes above (true) or below the price.
pub fn alert(typed: &str) -> (&str, Option<(bool, f64)>) {
    match typed.split_once(['>', '<']) {
        Some((sym, at)) => (sym, at.parse().ok().map(|v| (typed.contains('>'), v))),
        None => (typed, None),
    }
}

/// What to say when a price moved across its alert, if it did.
fn crossed(typed: &str, before: f64, now: f64) -> Option<String> {
    let (sym, (above, at)) = match alert(typed) {
        (sym, Some(a)) => (sym, a),
        _ => return None,
    };
    let went = if above {
        before < at && now >= at
    } else {
        before > at && now <= at
    };
    went.then(|| {
        format!(
            "{sym} is {} {at} ({now:.2})",
            if above { "above" } else { "below" }
        )
    })
}

fn price(agent: &ureq::Agent, typed: &str) -> Result<Price, String> {
    let typed = alert(typed).0;
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?range=1d&interval=1d",
        yahoo_symbol(typed).replace('^', "%5E")
    );
    let v: serde_json::Value = agent
        .get(&url)
        .header("User-Agent", "Mozilla/5.0")
        .call()
        .map_err(|e| short(&e.to_string()))?
        .body_mut()
        .read_json()
        .map_err(|e| short(&e.to_string()))?;
    let meta = &v["chart"]["result"][0]["meta"];
    let now = meta["regularMarketPrice"]
        .as_f64()
        .ok_or_else(|| crate::i18n::trf("No price for {}", &[&(typed)]))?;
    let before = meta["chartPreviousClose"]
        .as_f64()
        .or(meta["previousClose"].as_f64())
        .unwrap_or(now);
    Ok(Price {
        symbol: typed.to_string(),
        price: now,
        change: if before > 0.0 {
            (now / before - 1.0) * 100.0
        } else {
            0.0
        },
    })
}

fn short(e: &str) -> String {
    let e = e.split(':').next().unwrap_or(e).trim();
    e.chars().take(40).collect()
}

/// The US AQI's band names, worst last.
pub fn aqi_label(aqi: u32) -> &'static str {
    match aqi {
        0..=50 => "Good",
        51..=100 => "Moderate",
        101..=150 => "Unhealthy for some",
        151..=200 => "Unhealthy",
        201..=300 => "Very unhealthy",
        _ => "Hazardous",
    }
}

/// A calculator line: + - * / % ^, brackets, decimals and a leading minus.
pub fn calc(text: &str) -> Option<f64> {
    let chars: Vec<char> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| {
            if c == '×' || c == 'x' {
                '*'
            } else if c == '÷' {
                '/'
            } else if c == ',' {
                '.'
            } else {
                c
            }
        })
        .collect();
    let mut at = 0;
    let v = sum(&chars, &mut at)?;
    (at == chars.len() && v.is_finite()).then_some(v)
}

fn sum(s: &[char], at: &mut usize) -> Option<f64> {
    let mut v = product(s, at)?;
    while let Some(&op) = s.get(*at).filter(|c| matches!(c, '+' | '-')) {
        *at += 1;
        let r = product(s, at)?;
        v = if op == '+' { v + r } else { v - r };
    }
    Some(v)
}

fn product(s: &[char], at: &mut usize) -> Option<f64> {
    let mut v = power(s, at)?;
    while let Some(&op) = s.get(*at).filter(|c| matches!(c, '*' | '/' | '%')) {
        *at += 1;
        let r = power(s, at)?;
        v = match op {
            '*' => v * r,
            '/' => v / r,
            _ => v % r,
        };
    }
    Some(v)
}

fn power(s: &[char], at: &mut usize) -> Option<f64> {
    let base = unary(s, at)?;
    if s.get(*at) == Some(&'^') {
        *at += 1;
        return Some(base.powf(power(s, at)?)); // right to left: 2^3^2 = 2^9
    }
    Some(base)
}

fn unary(s: &[char], at: &mut usize) -> Option<f64> {
    match s.get(*at)? {
        '-' => {
            *at += 1;
            Some(-unary(s, at)?)
        }
        '(' => {
            *at += 1;
            let v = sum(s, at)?;
            (s.get(*at) == Some(&')')).then(|| *at += 1)?;
            Some(v)
        }
        _ => {
            let start = *at;
            while s.get(*at).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                *at += 1;
            }
            s[start..*at].iter().collect::<String>().parse().ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::calc;

    #[test]
    fn calculator() {
        assert_eq!(calc("2+3*4"), Some(14.0));
        assert_eq!(calc("(2+3)*4"), Some(20.0));
        assert_eq!(calc("-3 + 10 / 4"), Some(-0.5));
        assert_eq!(calc("2^3^2"), Some(512.0));
        assert_eq!(calc("7 % 3"), Some(1.0));
        assert_eq!(calc("1,5 × 2"), Some(3.0));
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("2+"), None);
        assert_eq!(calc("(1"), None);
        assert_eq!(calc(""), None);
    }

    #[test]
    fn currency_pairs() {
        assert_eq!(
            super::parse_pairs("usd eur, eur-vnd"),
            vec!["USD/EUR", "EUR/VND"]
        );
        assert_eq!(
            super::parse_pairs("USD/JPY; nonsense; GBP to USD"),
            vec!["USD/JPY", "GBP/USD"]
        );
        assert!(super::parse_pairs("").is_empty());
    }

    #[test]
    fn symbols() {
        assert_eq!(super::yahoo_symbol("btc"), "BTC-USD");
        assert_eq!(super::yahoo_symbol("EURUSD"), "EURUSD=X");
        assert_eq!(super::yahoo_symbol("^GSPC"), "^GSPC");
        assert_eq!(super::yahoo_symbol("AAPL"), "AAPL");
        assert_eq!(
            super::parse_symbols("aapl, btc aapl;msft nvda"),
            vec!["AAPL", "BTC", "MSFT"]
        );
        assert_eq!(
            super::parse_symbols("btc>70000 btc eth"),
            ["BTC>70000", "ETH"]
        );
        assert_eq!(super::alert("BTC>70000"), ("BTC", Some((true, 70000.0))));
        assert_eq!(super::alert("AAPL<180"), ("AAPL", Some((false, 180.0))));
        assert_eq!(super::alert("AAPL"), ("AAPL", None));
        assert_eq!(
            super::crossed("BTC>70000", 69000.0, 70100.0).as_deref(),
            Some("BTC is above 70000 (70100.00)")
        );
        assert_eq!(
            super::crossed("BTC>70000", 70100.0, 71000.0),
            None,
            "only once"
        );
        assert!(super::crossed("AAPL<180", 181.0, 179.5).is_some());
        assert_eq!(super::crossed("AAPL", 1.0, 999.0), None);
    }

    #[test]
    fn aqi_bands() {
        assert_eq!(super::aqi_label(15), "Good");
        assert_eq!(super::aqi_label(55), "Moderate");
        assert_eq!(super::aqi_label(320), "Hazardous");
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "uses the network"]
    fn ping_and_air() {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(8)))
            .build()
            .into();
        eprintln!("ping {:?}", super::ping(""));
        eprintln!("air {:?}", super::air(&agent, 51.5, -0.1));
        eprintln!("rates {:?}", super::rates(&agent, "USD/EUR,EUR/VND"));
        eprintln!(
            "prices {:?}",
            ["AAPL", "BTC", "EURUSD", "^GSPC"]
                .map(|s| super::price(&agent, s).map(|p| (p.price, p.change)))
        );
    }
}
