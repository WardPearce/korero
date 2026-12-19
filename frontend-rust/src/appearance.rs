//! Appearance preferences: which theme is active, custom themes, frosted glass and title bar.
//!
//! Mirrors `Appearance` in `frontend/src/lib/theme.ts`. It's saved as JSON in the same shape the
//! web client keeps in `localStorage` (`vnx.chat:appearance`), and theme files use the web's export
//! format (`{ "version": 1, "theme": { ... } }`), so themes move freely between the two apps.

use crate::i18n::t;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::theme::{self, Density, Theme, COLOR_FIELDS, GLASS_DEFAULT, GLASS_MAX, GLASS_MIN, MAX_NAME_LENGTH};

/// The largest theme file accepted on import, as in the web client.
const MAX_IMPORT_BYTES: u64 = 16_384;
const CONFIG_DIR_NAME: &str = "korero-gpui";

#[derive(Clone, PartialEq, Debug)]
pub struct Appearance {
    pub active: String,
    pub custom: Vec<Theme>,
    pub glassmorphism: bool,
    pub glass_intensity: u8,
    pub native_title_bar: bool,
    /// Switch between `light_theme` and `dark_theme` to match the system, instead of using `active`.
    pub follow_system: bool,
    pub light_theme: String,
    pub dark_theme: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            active: theme::DEFAULT_ID.into(),
            custom: Vec::new(),
            glassmorphism: false,
            glass_intensity: GLASS_DEFAULT,
            native_title_bar: false,
            follow_system: false,
            light_theme: theme::DEFAULT_LIGHT_ID.into(),
            dark_theme: theme::DEFAULT_ID.into(),
        }
    }
}

impl Appearance {
    pub fn theme_by_id(&self, id: &str) -> Option<&Theme> {
        theme::built_in_by_id(id).or_else(|| self.custom.iter().find(|theme| theme.id == id))
    }

    /// The theme on screen: the system's light or dark pick when following it, otherwise `active`.
    pub fn theme_for(&self, system_dark: bool) -> &Theme {
        if !self.follow_system {
            return self.theme_by_id(&self.active).unwrap_or(theme::default_theme());
        }
        if system_dark {
            self.theme_by_id(&self.dark_theme).unwrap_or(theme::default_theme())
        } else {
            self.theme_by_id(&self.light_theme)
                .or_else(|| theme::built_in_by_id(theme::DEFAULT_LIGHT_ID))
                .unwrap_or(theme::default_theme())
        }
    }

    /// Whether a theme is in use: the active one, or either pick when following the system.
    pub fn is_selected(&self, id: &str, system_dark: bool) -> bool {
        if self.follow_system {
            self.light_theme == id || self.dark_theme == id
        } else {
            self.theme_for(system_dark).id == id
        }
    }

    pub fn is_custom(&self, id: &str) -> bool {
        self.custom.iter().any(|theme| theme.id == id)
    }

    /// Frosted-glass strength when it's on.
    pub fn glass(&self) -> Option<u8> {
        self.glassmorphism.then_some(self.glass_intensity)
    }

    /// Make `theme` the active theme, or fill the matching light/dark pick when following the system.
    pub fn select(&mut self, theme: &Theme) {
        if self.follow_system {
            *self.system_slot(theme.dark) = theme.id.clone();
        } else {
            self.active = theme.id.clone();
        }
    }

    pub fn system_slot(&mut self, dark: bool) -> &mut String {
        if dark { &mut self.dark_theme } else { &mut self.light_theme }
    }

    /// Turn following the system on or off, keeping what's on screen.
    pub fn set_follow_system(&mut self, follow: bool, system_dark: bool) {
        let shown = self.theme_for(system_dark).clone();
        self.follow_system = follow;
        if follow {
            *self.system_slot(shown.dark) = shown.id;
        } else {
            self.active = shown.id;
        }
    }

    /// Add or replace a custom theme and make it active.
    pub fn save_custom(&mut self, theme: Theme) {
        match self.custom.iter_mut().find(|existing| existing.id == theme.id) {
            Some(existing) => *existing = theme.clone(),
            None => self.custom.push(theme.clone()),
        }
        self.active = theme.id.clone();
        if self.follow_system {
            *self.system_slot(theme.dark) = theme.id;
        }
    }

    /// Remove a custom theme, falling back to the defaults wherever it was picked.
    pub fn delete_custom(&mut self, id: &str) {
        self.custom.retain(|theme| theme.id != id);
        if self.active == id {
            self.active = theme::DEFAULT_ID.into();
        }
        if self.light_theme == id {
            self.light_theme = theme::DEFAULT_LIGHT_ID.into();
        }
        if self.dark_theme == id {
            self.dark_theme = theme::DEFAULT_ID.into();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Storage
    // -----------------------------------------------------------------------------------------

    /// The appearance file in the shared app directory. New Windows profiles use Local AppData
    /// by default. An absolute `XDG_CONFIG_HOME` overrides the platform default.
    pub fn path() -> Option<PathBuf> {
        let base = config_home(cfg!(windows), |name| std::env::var_os(name).map(PathBuf::from))?;
        Some(base.join(CONFIG_DIR_NAME).join("appearance.json"))
    }

    /// The saved appearance, or the default when there's none or it can't be read.
    pub fn load() -> Appearance {
        Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(|data| data.get("version") == Some(&json!(1)))
            .and_then(|data| parse_appearance(&data))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path().ok_or_else(|| std::io::Error::other("no config directory"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut data = self.to_json();
        data["version"] = json!(1);
        std::fs::write(path, serde_json::to_string_pretty(&data).unwrap_or_default())
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "active": self.active,
            "custom": self.custom.iter().map(|theme| {
                let mut value = theme_to_json(theme);
                value["id"] = json!(theme.id);
                value
            }).collect::<Vec<_>>(),
            "glassmorphism": self.glassmorphism,
            "glassIntensity": self.glass_intensity,
            "nativeTitleBar": self.native_title_bar,
            "followSystem": self.follow_system,
            "lightTheme": self.light_theme,
            "darkTheme": self.dark_theme,
        })
    }
}

fn config_home(windows: bool, env_path: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    if let Some(explicit) = env_path("XDG_CONFIG_HOME").filter(|path| path.is_absolute()) {
        return Some(explicit);
    }

    let home = env_path("HOME").map(|path| path.join(".config"));
    if !windows {
        return home;
    }

    // An earlier Windows build could save beneath HOME. Explorer may expose that same home
    // directory as USERPROFILE only, so look for an existing profile in both places.
    let user_profile = env_path("USERPROFILE").map(|path| path.join(".config"));
    let existing = home
        .iter()
        .chain(user_profile.iter())
        .find(|path| path.is_absolute() && path.join(CONFIG_DIR_NAME).is_dir())
        .cloned();
    existing
        .or_else(|| env_path("LOCALAPPDATA").filter(|path| path.is_absolute()))
        .or(home)
}

/// A fresh custom theme ID, in the web client's `custom-<uuid>` format.
pub fn new_custom_id() -> String {
    format!("custom-{}", uuid::Uuid::new_v4())
}

fn is_custom_id(id: &str) -> bool {
    id.strip_prefix("custom-")
        .is_some_and(|rest| rest.len() == 36 && rest.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
}

/// A theme as the web client stores and exports it (without its ID).
pub fn theme_to_json(theme: &Theme) -> Value {
    let colors: Map<String, Value> =
        COLOR_FIELDS.iter().zip(theme.colors).map(|(key, color)| (key.to_string(), json!(theme::format_hex(color)))).collect();
    json!({
        "name": theme.name,
        "scheme": if theme.dark { "dark" } else { "light" },
        "colors": colors,
        "radius": theme.radius,
        "density": theme.density.key(),
        "textSize": theme.text_size,
        "image": "",
    })
}

/// `parseTheme` from theme.ts: validates every field and rejects the theme if any is out of range.
/// The returned theme has an empty ID.
pub fn parse_theme(data: &Value) -> Option<Theme> {
    let name = data.get("name")?.as_str()?.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LENGTH {
        return None;
    }
    let dark = match data.get("scheme")?.as_str()? {
        "dark" => true,
        "light" => false,
        _ => return None,
    };
    let radius = data.get("radius")?.as_u64().filter(|r| *r <= 24)? as u8;
    let text_size = data.get("textSize")?.as_u64().filter(|t| (90..=130).contains(t))? as u16;
    let density = Density::from_key(data.get("density")?.as_str()?)?;
    let palette = data.get("colors")?.as_object()?;
    let mut colors = [0u32; 14];
    for (index, key) in COLOR_FIELDS.iter().enumerate() {
        colors[index] = theme::parse_hex(palette.get(*key)?.as_str()?)?;
    }
    Some(Theme { id: String::new(), name: name.to_string(), dark, colors, radius, density, text_size })
}

/// `parseAppearance` from theme.ts: unknown or invalid entries fall back to defaults.
pub(crate) fn parse_appearance(data: &Value) -> Option<Appearance> {
    let active = data.get("active")?.as_str()?;
    let mut appearance = Appearance::default();
    for entry in data.get("custom")?.as_array()? {
        let id = entry.get("id").and_then(Value::as_str).filter(|id| is_custom_id(id));
        if let (Some(id), Some(mut theme)) = (id, parse_theme(entry)) {
            if !appearance.is_custom(id) {
                theme.id = id.to_string();
                appearance.custom.push(theme);
            }
        }
    }
    let known = |appearance: &Appearance, key: &str, fallback: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|id| appearance.theme_by_id(id).is_some())
            .unwrap_or(fallback)
            .to_string()
    };
    appearance.active = if appearance.theme_by_id(active).is_some() { active.to_string() } else { theme::DEFAULT_ID.into() };
    appearance.light_theme = known(&appearance, "lightTheme", theme::DEFAULT_LIGHT_ID);
    appearance.dark_theme = known(&appearance, "darkTheme", theme::DEFAULT_ID);
    appearance.glassmorphism = data.get("glassmorphism") == Some(&json!(true));
    appearance.native_title_bar = data.get("nativeTitleBar") == Some(&json!(true));
    appearance.follow_system = data.get("followSystem") == Some(&json!(true));
    appearance.glass_intensity = data
        .get("glassIntensity")
        .and_then(Value::as_f64)
        .map(|value| value.round().clamp(GLASS_MIN as f64, GLASS_MAX as f64) as u8)
        .unwrap_or(GLASS_DEFAULT);
    Some(appearance)
}

/// Read a theme file exported by either client.
pub fn import_theme(path: &Path) -> Result<Theme, &'static str> {
    let invalid = t("settings.appearance.invalidImport");
    let size = std::fs::metadata(path).map_err(|_| invalid)?.len();
    if size > MAX_IMPORT_BYTES {
        return Err(invalid);
    }
    let text = std::fs::read_to_string(path).map_err(|_| invalid)?;
    let data: Value = serde_json::from_str(&text).map_err(|_| invalid)?;
    if data.get("version") != Some(&json!(1)) {
        return Err(invalid);
    }
    parse_theme(data.get("theme").ok_or(invalid)?).ok_or(invalid)
}

/// Write a theme file in the web client's export format.
pub fn export_theme(theme: &Theme, path: &Path) -> std::io::Result<()> {
    let data = json!({ "version": 1, "theme": theme_to_json(theme) });
    std::fs::write(path, serde_json::to_string_pretty(&data).unwrap_or_default())
}

/// The web client's export file name: the theme name, lowercased, with runs of other characters
/// turned into dashes (`Catppuccin Frappé` → `catppuccin-frappe.json`).
pub fn export_file_name(theme: &Theme) -> String {
    let mut slug = String::new();
    for ch in theme.name.chars().flat_map(strip_diacritic).flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    format!("{}.json", if slug.is_empty() { "theme" } else { slug })
}

/// Drop the accent from common Latin letters (enough for theme names like Frappé or Kōrero).
fn strip_diacritic(ch: char) -> Option<char> {
    const FROM: &str = "àáâãäåāèéêëēìíîïīòóôõöōùúûüūñçÀÁÂÃÄÅĀÈÉÊËĒÌÍÎÏĪÒÓÔÕÖŌÙÚÛÜŪÑÇ";
    const TO: &str = "aaaaaaaeeeeeeiiiiiooooooouuuuuncAAAAAAAEEEEEIIIIIOOOOOOUUUUUNC";
    Some(FROM.chars().position(|c| c == ch).and_then(|i| TO.chars().nth(i)).unwrap_or(ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_uses_local_app_data_without_a_home_variable() {
        let app_data = std::env::temp_dir().join("AppData").join("Local");
        let base = config_home(true, |name| (name == "LOCALAPPDATA").then(|| app_data.clone()));
        assert_eq!(base, Some(app_data));
    }

    #[test]
    fn windows_finds_an_existing_profile_under_the_user_directory() {
        let user = tempfile::tempdir().unwrap();
        let legacy = user.path().join(".config");
        let app_data = user.path().join("AppData").join("Local");
        let base = || {
            config_home(true, |name| match name {
                "USERPROFILE" => Some(user.path().to_path_buf()),
                "LOCALAPPDATA" => Some(app_data.clone()),
                _ => None,
            })
        };

        assert_eq!(base(), Some(app_data.clone()));
        std::fs::create_dir_all(legacy.join(CONFIG_DIR_NAME)).unwrap();
        assert_eq!(base(), Some(legacy));
    }

    #[test]
    fn windows_honors_an_explicit_xdg_directory() {
        let temp = std::env::temp_dir();
        let explicit = temp.join("config");
        let base = config_home(true, |name| match name {
            "XDG_CONFIG_HOME" => Some(explicit.clone()),
            "LOCALAPPDATA" => Some(temp.join("AppData").join("Local")),
            _ => None,
        });
        assert_eq!(base, Some(explicit));
    }

    #[test]
    fn appearance_round_trips_through_json() {
        let mut appearance = Appearance::default();
        let mut custom = theme::built_in_by_id("nord").unwrap().clone();
        custom.id = new_custom_id();
        custom.name = "My Nord".into();
        custom.density = Density::Compact;
        appearance.save_custom(custom);
        appearance.glassmorphism = true;
        appearance.glass_intensity = 42;
        appearance.native_title_bar = true;
        let mut data = appearance.to_json();
        data["version"] = json!(1);
        assert_eq!(parse_appearance(&data), Some(appearance));
    }

    #[test]
    fn rejects_out_of_range_themes() {
        let mut data = theme_to_json(theme::default_theme());
        assert!(parse_theme(&data).is_some());
        data["radius"] = json!(30);
        assert!(parse_theme(&data).is_none());
        let mut data = theme_to_json(theme::default_theme());
        data["colors"]["primary"] = json!("teal");
        assert!(parse_theme(&data).is_none());
    }

    #[test]
    fn unknown_ids_fall_back_to_defaults() {
        let data = json!({ "version": 1, "active": "nope", "custom": [], "darkTheme": "gone" });
        let appearance = parse_appearance(&data).unwrap();
        assert_eq!(appearance.active, theme::DEFAULT_ID);
        assert_eq!(appearance.dark_theme, theme::DEFAULT_ID);
        assert!(!appearance.native_title_bar);
    }

    #[test]
    fn follow_system_keeps_the_shown_theme() {
        let mut appearance = Appearance { active: "dracula".into(), ..Appearance::default() };
        appearance.set_follow_system(true, false);
        assert_eq!(appearance.dark_theme, "dracula");
        assert_eq!(appearance.theme_for(true).id, "dracula");
        assert_eq!(appearance.theme_for(false).id, theme::DEFAULT_LIGHT_ID);
    }

    #[test]
    fn deleting_the_active_custom_theme_restores_the_default() {
        let mut appearance = Appearance::default();
        let mut custom = theme::default_theme().clone();
        custom.id = new_custom_id();
        let id = custom.id.clone();
        appearance.save_custom(custom);
        appearance.delete_custom(&id);
        assert_eq!(appearance.active, theme::DEFAULT_ID);
        assert!(appearance.custom.is_empty());
    }

    #[test]
    fn export_names_match_the_web_client() {
        let mut theme = theme::default_theme().clone();
        theme.name = "Catppuccin Frappé".into();
        assert_eq!(export_file_name(&theme), "catppuccin-frappe.json");
        theme.name = "Kōrero".into();
        assert_eq!(export_file_name(&theme), "korero.json");
        theme.name = "!!!".into();
        assert_eq!(export_file_name(&theme), "theme.json");
    }

    #[test]
    fn built_in_themes_parse_after_export() {
        for theme in theme::built_in() {
            let parsed = parse_theme(&theme_to_json(theme)).expect(&theme.name);
            assert_eq!(parsed.colors, theme.colors, "{}", theme.name);
        }
    }
}
