//! Translations from `locales/<code>.json`. Each file starts as a copy of the web client's
//! (`frontend/src/lib/i18n/locales`), so both clients share keys and wording, plus a `native`
//! section for text only this client shows. The crate builds without the web client checked out.
//!
//! - `t("settings.update.title")` returns the text for the current language.
//! - `t_with("settings.update.version", &[("version", &VERSION)])` fills `{{version}}`. With a
//!   `count` argument, i18next's plural keys (`key_one`, `key_other`) are chosen as in English.
//!
//! Every language is loaded once and kept for the life of the app, so `t` can return
//! `&'static str` and stand in for a string literal anywhere.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

use crate::state::prefs::Language;

/// Each language: its code and its file.
const SOURCES: &[(&str, &str)] = &[("en", include_str!("../locales/en.json"))];

struct Locale {
    code: &'static str,
    strings: HashMap<String, &'static str>,
}

static LOCALES: LazyLock<Vec<Locale>> = LazyLock::new(|| {
    SOURCES
        .iter()
        .map(|(code, source)| {
            let value: Value = serde_json::from_str(source).unwrap_or_else(|error| panic!("locale {code} is not valid JSON: {error}"));
            let mut strings = HashMap::new();
            flatten(&value, String::new(), &mut strings);
            Locale { code, strings }
        })
        .collect()
});

/// Index into `LOCALES` of the language in use.
static CURRENT: AtomicUsize = AtomicUsize::new(0);
/// Keys with no text anywhere, leaked once each so `t` can still return them.
static MISSING: LazyLock<Mutex<HashMap<String, &'static str>>> = LazyLock::new(Default::default);

fn flatten(value: &Value, prefix: String, into: &mut HashMap<String, &'static str>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let key = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                flatten(value, key, into);
            }
        }
        Value::String(text) => {
            into.insert(prefix, Box::leak(text.clone().into_boxed_str()));
        }
        _ => {}
    }
}

fn lookup(key: &str) -> Option<&'static str> {
    let locales = &*LOCALES;
    let current = locales.get(CURRENT.load(Ordering::Relaxed)).and_then(|locale| locale.strings.get(key));
    // Untranslated text falls back to English, as i18next's `fallbackLng` does.
    current.or_else(|| locales.first()?.strings.get(key)).copied()
}

/// The text for `key` in the current language.
pub fn t(key: &str) -> &'static str {
    if let Some(text) = lookup(key) {
        return text;
    }
    let mut missing = MISSING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    missing.entry(key.to_owned()).or_insert_with(|| {
        eprintln!("korero: missing translation for {key}");
        Box::leak(key.to_owned().into_boxed_str())
    })
}

/// The text for `key` with each `{{name}}` filled from `args`. A `count` argument picks
/// `key_one` or `key_other` when they exist.
pub fn t_with(key: &str, args: &[(&str, &dyn Display)]) -> String {
    let count = args.iter().find(|(name, _)| *name == "count").map(|(_, value)| value.to_string());
    let plural = count.and_then(|count| {
        let form = if count.trim() == "1" { "one" } else { "other" };
        lookup(&format!("{key}_{form}"))
    });
    let template = plural.unwrap_or_else(|| t(key));
    interpolate(template, args)
}

fn interpolate(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = after[..end].trim();
        // i18next allows formatting hints such as `{{count, number}}`; only the name matters.
        let name = name.split(',').next().unwrap_or(name).trim();
        match args.iter().find(|(arg, _)| *arg == name) {
            Some((_, value)) => out.push_str(&value.to_string()),
            None => out.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// The language code for a preference: a supported system language, or English.
fn code_for(language: Language) -> &'static str {
    match language {
        Language::English => "en",
        Language::System => {
            let system = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty())).unwrap_or_default();
            // "mi_NZ.UTF-8" → "mi"
            let base = system.split(['_', '.', '@', '-']).next().unwrap_or_default().to_owned();
            LOCALES.iter().find(|locale| locale.code == base).map_or("en", |locale| locale.code)
        }
    }
}

/// Uses the language the General page chose. Views read `t` as they render, so the next frame
/// shows the new language.
pub fn set_language(language: Language) {
    let code = code_for(language);
    let index = LOCALES.iter().position(|locale| locale.code == code).unwrap_or(0);
    CURRENT.store(index, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_locale_files() {
        assert_eq!(t("settings.update.title"), "Update");
        assert_eq!(t("native.admin.tabs.overview"), "Overview");
    }

    #[test]
    fn fills_placeholders_and_plurals() {
        assert_eq!(interpolate("Version {{version}} is ready.", &[("version", &"1.2.3")]), "Version 1.2.3 is ready.");
        assert_eq!(interpolate("{{ count, number }} left", &[("count", &4)]), "4 left");
        assert_eq!(interpolate("Keep {{unknown}}", &[]), "Keep {{unknown}}");
        assert_eq!(t_with("chat.embed.showPreviews", &[("count", &1)]), "Show link preview");
        assert_eq!(t_with("chat.embed.showPreviews", &[("count", &3)]), "Show 3 link previews");
    }

    /// Every key the source asks for exists, so a typo fails here rather than showing a key.
    #[test]
    fn every_key_in_the_source_exists() {
        // Keys in `t("…")` and `t_with("…"`.
        fn keys(text: &str) -> Vec<String> {
            let mut keys = Vec::new();
            for opener in ["t(\"", "t_with(\""] {
                for (at, _) in text.match_indices(opener) {
                    let before = text[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let rest = &text[at + opener.len()..];
                    let key: String = rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.')).collect();
                    if rest[key.len()..].starts_with('"') && key.contains('.') {
                        keys.push(key);
                    }
                }
            }
            keys
        }
        let mut missing = Vec::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs") && !path.ends_with("i18n.rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for key in keys(&text) {
                        let plural = lookup(&format!("{key}_one")).is_some() && lookup(&format!("{key}_other")).is_some();
                        if lookup(&key).is_none() && !plural {
                            missing.push(format!("{}: {key}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "missing translation keys:\n{}", missing.join("\n"));
    }
}
