//! Brim in other languages. Text is written in English in the code and passed
//! through `tr`, which looks it up in the chosen language's table
//! (`src/lang/<code>.txt`: one "English<TAB>translation" per line). Text with
//! no entry stays English, so a table can grow a batch at a time.

use std::collections::HashMap;
use std::sync::RwLock;

/// The languages Settings offers: code and the language's own name.
pub const LANGS: [(&str, &str); 21] = [
    ("en", "English"),
    ("vi", "Tiếng Việt"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("th", "ไทย"),
    ("id", "Bahasa Indonesia"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt-BR", "Português (Brasil)"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("cs", "Čeština"),
    ("sv", "Svenska"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("hu", "Magyar"),
];

fn file(code: &str) -> &'static str {
    match code {
        "vi" => include_str!("lang/vi.txt"),
        "zh-Hans" => include_str!("lang/zh-Hans.txt"),
        "zh-Hant" => include_str!("lang/zh-Hant.txt"),
        "ja" => include_str!("lang/ja.txt"),
        "ko" => include_str!("lang/ko.txt"),
        "th" => include_str!("lang/th.txt"),
        "id" => include_str!("lang/id.txt"),
        "de" => include_str!("lang/de.txt"),
        "fr" => include_str!("lang/fr.txt"),
        "es" => include_str!("lang/es.txt"),
        "it" => include_str!("lang/it.txt"),
        "pt-BR" => include_str!("lang/pt-BR.txt"),
        "nl" => include_str!("lang/nl.txt"),
        "pl" => include_str!("lang/pl.txt"),
        "cs" => include_str!("lang/cs.txt"),
        "sv" => include_str!("lang/sv.txt"),
        "tr" => include_str!("lang/tr.txt"),
        "ru" => include_str!("lang/ru.txt"),
        "uk" => include_str!("lang/uk.txt"),
        "hu" => include_str!("lang/hu.txt"),
        _ => "",
    }
}

fn parse(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

static TABLE: RwLock<Option<HashMap<&'static str, &'static str>>> = RwLock::new(None);

/// Use `code` from now on; "" follows Windows' display language.
pub fn set(code: &str) {
    let code = if code.is_empty() {
        windows_language()
    } else {
        code
    };
    *TABLE.write().unwrap() = Some(parse(file(code)));
}

/// `english` in the chosen language, or as it is.
pub fn tr(english: &str) -> &str {
    TABLE
        .read()
        .unwrap()
        .as_ref()
        .and_then(|t| t.get(english).copied())
        .unwrap_or(english)
}

/// `tr` for text with values in it: each "{}" takes the next of `args`, in order.
pub fn trf(english: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    for (i, part) in tr(english).split("{}").enumerate() {
        if i > 0
            && let Some(a) = args.next()
        {
            out.push_str(&a.to_string());
        }
        out.push_str(part);
    }
    out
}

/// The closest of `LANGS` to Windows' display language, or English.
pub fn windows_language() -> &'static str {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    let name = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
    pick(&name)
}

fn pick(locale: &str) -> &'static str {
    let l = locale.to_ascii_lowercase();
    if l.starts_with("zh") {
        return if ["tw", "hk", "mo", "hant"].iter().any(|t| l.contains(t)) {
            "zh-Hant"
        } else {
            "zh-Hans"
        };
    }
    if l.starts_with("pt") {
        return "pt-BR";
    }
    let base = l.split('-').next().unwrap_or("");
    LANGS
        .iter()
        .map(|l| l.0)
        .find(|c| *c == base)
        .unwrap_or("en")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(pick("vi-VN"), "vi");
        assert_eq!(pick("zh-TW"), "zh-Hant");
        assert_eq!(pick("zh-CN"), "zh-Hans");
        assert_eq!(pick("pt-PT"), "pt-BR");
        assert_eq!(pick("ar-SA"), "en");
    }

    #[test]
    fn trf_fills_holes_in_order() {
        assert_eq!(trf("{}h {}m left", &[&2, &"05"]), "2h 05m left");
        assert_eq!(trf("Week {}", &[]), "Week ");
    }

    /// Every table parses, and each English key still appears in the code as a
    /// string, so renamed text doesn't leave dead entries behind.
    #[test]
    fn tables_match_the_code() {
        let mut code = String::new();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for dir in [src.clone(), src.join("tabs")] {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                if e.path().extension().is_some_and(|x| x == "rs") {
                    code.push_str(&std::fs::read_to_string(e.path()).unwrap());
                }
            }
        }
        let english: std::collections::HashSet<&str> = parse(file("vi")).keys().copied().collect();
        for (c, _) in &LANGS[1..] {
            let t = file(c);
            for (i, line) in t.lines().enumerate() {
                assert!(line.split('\t').count() == 2, "{c} line {}: {line}", i + 1);
            }
            let keys: std::collections::HashSet<&str> = parse(t).keys().copied().collect();
            assert_eq!(keys.len(), t.lines().count(), "{c}: repeated keys");
            for (k, v) in parse(t) {
                assert!(
                    code.contains(&format!("\"{k}\"")),
                    "{c}: \"{k}\" isn't in the code"
                );
                // trf fills holes in order, so a translation keeps every one.
                assert_eq!(k.matches("{}").count(), v.matches("{}").count(), "{c}: {k}");
            }
            // Every language translates the same text.
            assert_eq!(keys, english, "{c} differs from vi");
        }
    }
}
