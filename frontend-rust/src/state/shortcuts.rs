//! Keyboard shortcuts, in the same format as the Electron client (`electron/shortcuts.mjs` and
//! `src/lib/media/talk-shortcut.ts`).
//!
//! A shortcut is one key, mouse side button or left/right modifier on its own, or up to two of
//! Control, Alt, Shift and Meta (either side) plus one key, written as DOM codes joined by "+":
//! `Control+Shift+KeyL`, `KeyV`, `ControlRight` or `Mouse4`.
//!
//! Shortcuts only listen. In-window they come from GPUI's key events, which can't tell left from
//! right modifiers; system-wide (X11 and Windows, see `crate::global_keys`) they come from raw key
//! state, which can.

use crate::i18n::t;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A modifier family and its left and right keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    Control,
    Alt,
    Shift,
    Meta,
}

impl Family {
    pub const ALL: [Family; 4] = [Family::Control, Family::Alt, Family::Shift, Family::Meta];

    pub fn name(self) -> &'static str {
        match self {
            Family::Control => "Control",
            Family::Alt => "Alt",
            Family::Shift => "Shift",
            Family::Meta => "Meta",
        }
    }

    pub fn codes(self) -> [&'static str; 2] {
        match self {
            Family::Control => ["ControlLeft", "ControlRight"],
            Family::Alt => ["AltLeft", "AltRight"],
            Family::Shift => ["ShiftLeft", "ShiftRight"],
            Family::Meta => ["MetaLeft", "MetaRight"],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Family::Control => "Ctrl",
            Family::Alt => "Alt",
            Family::Shift => "Shift",
            Family::Meta => "Super",
        }
    }

    fn parse(name: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|family| family.name() == name)
    }

    /// The family a left or right modifier code belongs to.
    pub fn of(code: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|family| family.codes().contains(&code))
    }
}

/// Every DOM code a shortcut key may be, with its Linux evdev code (X11 keycode - 8) and its
/// Windows virtual-key code. `None` for the virtual key means it moves with the keyboard layout
/// and is resolved from the scan code (the evdev code) instead.
pub fn key_table() -> &'static [(String, u32, Option<u32>)] {
    static TABLE: std::sync::OnceLock<Vec<(String, u32, Option<u32>)>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let fixed: &[(&str, u32, Option<u32>)] = &[
            ("Escape", 1, Some(0x1b)),
            ("Minus", 12, None),
            ("Equal", 13, None),
            ("Backspace", 14, Some(0x08)),
            ("Tab", 15, Some(0x09)),
            ("BracketLeft", 26, None),
            ("BracketRight", 27, None),
            ("Enter", 28, Some(0x0d)),
            ("Semicolon", 39, None),
            ("Quote", 40, None),
            ("Backquote", 41, None),
            ("Backslash", 43, None),
            ("Comma", 51, None),
            ("Period", 52, None),
            ("Slash", 53, None),
            ("Space", 57, Some(0x20)),
            ("CapsLock", 58, Some(0x14)),
            ("NumLock", 69, Some(0x90)),
            ("ScrollLock", 70, Some(0x91)),
            ("IntlBackslash", 86, None),
            ("NumpadMultiply", 55, Some(0x6a)),
            ("NumpadSubtract", 74, Some(0x6d)),
            ("NumpadAdd", 78, Some(0x6b)),
            ("NumpadDecimal", 83, Some(0x6e)),
            ("NumpadEnter", 96, Some(0x0d)),
            ("NumpadDivide", 98, Some(0x6f)),
            ("PrintScreen", 99, Some(0x2c)),
            ("Home", 102, Some(0x24)),
            ("ArrowUp", 103, Some(0x26)),
            ("PageUp", 104, Some(0x21)),
            ("ArrowLeft", 105, Some(0x25)),
            ("ArrowRight", 106, Some(0x27)),
            ("End", 107, Some(0x23)),
            ("ArrowDown", 108, Some(0x28)),
            ("PageDown", 109, Some(0x22)),
            ("Insert", 110, Some(0x2d)),
            ("Delete", 111, Some(0x2e)),
            ("Pause", 119, Some(0x13)),
            ("ContextMenu", 127, Some(0x5d)),
            ("ControlLeft", 29, Some(0xa2)),
            ("ShiftLeft", 42, Some(0xa0)),
            ("ShiftRight", 54, Some(0xa1)),
            ("AltLeft", 56, Some(0xa4)),
            ("ControlRight", 97, Some(0xa3)),
            ("AltRight", 100, Some(0xa5)),
            ("MetaLeft", 125, Some(0x5b)),
            ("MetaRight", 126, Some(0x5c)),
        ];
        let mut table: Vec<(String, u32, Option<u32>)> = fixed.iter().map(|(code, evdev, vk)| (code.to_string(), *evdev, *vk)).collect();
        for (row, start) in [("QWERTYUIOP", 16), ("ASDFGHJKL", 30), ("ZXCVBNM", 44)] {
            for (index, letter) in row.chars().enumerate() {
                table.push((format!("Key{letter}"), start + index as u32, None));
            }
        }
        for digit in 1..=10u32 {
            table.push((format!("Digit{}", digit % 10), digit + 1, None));
        }
        for (digit, evdev) in [(0, 82), (1, 79), (2, 80), (3, 81), (4, 75), (5, 76), (6, 77), (7, 71), (8, 72), (9, 73)] {
            table.push((format!("Numpad{digit}"), evdev, Some(0x60 + digit)));
        }
        for number in 1..=24u32 {
            let evdev = if number <= 10 { 58 + number } else if number <= 12 { 76 + number } else { 170 + number };
            table.push((format!("F{number}"), evdev, Some(0x6f + number)));
        }
        table
    })
}

/// Mouse side buttons: DOM-style name, X11 button number and Windows virtual key.
pub const BUTTONS: [(&str, u8, u32); 2] = [("Mouse4", 8, 0x05), ("Mouse5", 9, 0x06)];

fn is_known_key(code: &str) -> bool {
    key_table().iter().any(|(name, _, _)| name == code) || BUTTONS.iter().any(|(name, _, _)| *name == code)
}

/// A parsed, valid shortcut.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub modifiers: Vec<Family>,
    pub key: String,
}

impl Shortcut {
    /// Parses `Control+Shift+KeyL`. Rejects unknown keys, more than two modifiers, repeated
    /// modifiers, and a modifier key combined with others.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = parts.pop()?;
        if !is_known_key(key) || parts.len() > 2 {
            return None;
        }
        let mut modifiers = Vec::new();
        for part in parts {
            let family = Family::parse(part)?;
            if modifiers.contains(&family) {
                return None;
            }
            modifiers.push(family);
        }
        if !modifiers.is_empty() && Family::of(key).is_some() {
            return None;
        }
        Some(Shortcut { modifiers, key: key.to_string() })
    }

    /// The Electron client's default talk shortcut.
    pub fn default_talk() -> Shortcut {
        Shortcut { modifiers: vec![Family::Alt], key: "KeyV".into() }
    }

    pub fn default_whisper() -> Shortcut {
        Shortcut { modifiers: vec![Family::Alt], key: "KeyB".into() }
    }

    /// `Alt + V`, `Right Ctrl`, `Mouse 4`.
    pub fn label(&self) -> String {
        self.modifiers.iter().map(|family| family.label().to_string()).chain([key_label(&self.key)]).collect::<Vec<_>>().join(" + ")
    }

    /// Whether pressing it would type text into a focused field: a plain printable key.
    pub fn types_text(&self) -> bool {
        let printable = self.key.starts_with("Key")
            || self.key.starts_with("Digit")
            || self.key == "Space"
            || matches!(self.key.as_str(), "Minus" | "Equal" | "BracketLeft" | "BracketRight" | "Semicolon" | "Quote" | "Backquote" | "Backslash" | "Comma" | "Period" | "Slash");
        printable && self.modifiers.iter().all(|family| *family == Family::Shift)
    }

    /// Whether `held` presses this shortcut: all of its keys are down and no other modifier is.
    pub fn pressed_by(&self, held: &HashSet<String>) -> bool {
        if !held.contains(&self.key) {
            return false;
        }
        let own = Family::of(&self.key);
        Family::ALL.into_iter().all(|family| {
            let down = family.codes().iter().any(|code| (own != Some(family) || *code != self.key) && held.contains(*code));
            down == self.modifiers.contains(&family)
        })
    }

    /// Whether every key of a pressed shortcut is still held.
    pub fn held_by(&self, held: &HashSet<String>) -> bool {
        held.contains(&self.key) && self.modifiers.iter().all(|family| family.codes().iter().any(|code| held.contains(*code)))
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for family in &self.modifiers {
            write!(f, "{}+", family.name())?;
        }
        f.write_str(&self.key)
    }
}

impl Serialize for Shortcut {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Shortcut {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// Profiles written before shortcuts used DOM codes stored the talk shortcut as GPUI key
        /// names: `{ "key": "v", "alt": true }`.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Text(String),
            Legacy {
                key: String,
                #[serde(default)]
                alt: bool,
                #[serde(default)]
                ctrl: bool,
                #[serde(default)]
                shift: bool,
                #[serde(default)]
                platform: bool,
            },
        }
        match Stored::deserialize(deserializer)? {
            Stored::Text(text) => Shortcut::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("invalid shortcut {text:?}"))),
            Stored::Legacy { key, alt, ctrl, shift, platform } => {
                let code = code_for_gpui_key(&key).ok_or_else(|| serde::de::Error::custom(format!("invalid key {key:?}")))?;
                let modifiers = [(ctrl, Family::Control), (alt, Family::Alt), (shift, Family::Shift), (platform, Family::Meta)]
                    .into_iter()
                    .filter_map(|(held, family)| held.then_some(family))
                    .collect();
                Ok(Shortcut { modifiers, key: code })
            }
        }
    }
}

fn key_label(code: &str) -> String {
    if let Some(letter) = code.strip_prefix("Key") {
        return letter.to_string();
    }
    if let Some(digit) = code.strip_prefix("Digit") {
        return digit.to_string();
    }
    if let Some(rest) = code.strip_prefix("Numpad") {
        let symbol = match rest {
            "Multiply" => "*",
            "Subtract" => "-",
            "Add" => "+",
            "Decimal" => ".",
            "Divide" => "/",
            "Enter" => "Enter",
            digit => digit,
        };
        return format!("Numpad {symbol}");
    }
    if let Some(family) = Family::of(code) {
        let side = if code.ends_with("Left") { "Left" } else { "Right" };
        return format!("{side} {}", family.label());
    }
    if let Some(number) = code.strip_prefix("Mouse") {
        return format!("Mouse {number}");
    }
    match code {
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Semicolon" => ";",
        "Quote" => "'",
        "Backquote" => "`",
        "Backslash" | "IntlBackslash" => "\\",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "PageUp" => "Page Up",
        "PageDown" => "Page Down",
        "CapsLock" => "Caps Lock",
        "NumLock" => "Num Lock",
        "ScrollLock" => "Scroll Lock",
        "PrintScreen" => "Print Screen",
        "ContextMenu" => "Menu",
        "Escape" => "Esc",
        other => other,
    }
    .to_string()
}

/// The DOM code for a GPUI key name (`"v"`, `"f8"`, `"space"`, `"["`). GPUI reports the
/// character the key types, so punctuation is read as on a US layout.
pub fn code_for_gpui_key(key: &str) -> Option<String> {
    let code = match key {
        "space" => "Space".into(),
        "escape" => "Escape".into(),
        "enter" => "Enter".into(),
        "tab" => "Tab".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "insert" => "Insert".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "up" => "ArrowUp".into(),
        "down" => "ArrowDown".into(),
        "left" => "ArrowLeft".into(),
        "right" => "ArrowRight".into(),
        "-" | "_" => "Minus".into(),
        "=" | "+" => "Equal".into(),
        "[" | "{" => "BracketLeft".into(),
        "]" | "}" => "BracketRight".into(),
        ";" | ":" => "Semicolon".into(),
        "'" | "\"" => "Quote".into(),
        "`" | "~" => "Backquote".into(),
        "\\" | "|" => "Backslash".into(),
        "," | "<" => "Comma".into(),
        "." | ">" => "Period".into(),
        "/" | "?" => "Slash".into(),
        key if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{}", key.to_ascii_uppercase()),
        key if key.len() == 1 && key.chars().all(|c| c.is_ascii_digit()) => format!("Digit{key}"),
        key => {
            let number: u32 = key.strip_prefix('f')?.parse().ok()?;
            if !(1..=24).contains(&number) {
                return None;
            }
            format!("F{number}")
        }
    };
    is_known_key(&code).then_some(code)
}

/// Turns a GPUI keystroke into a shortcut. GPUI's modifiers don't say which side, so they
/// become families.
pub fn from_keystroke(keystroke: &gpui::Keystroke) -> Option<Shortcut> {
    let key = code_for_gpui_key(&keystroke.key)?;
    let held = &keystroke.modifiers;
    let modifiers: Vec<Family> = [(held.control, Family::Control), (held.alt, Family::Alt), (held.shift, Family::Shift), (held.platform, Family::Meta)]
        .into_iter()
        .filter_map(|(down, family)| down.then_some(family))
        .collect();
    (modifiers.len() <= 2).then_some(Shortcut { modifiers, key })
}

/// The held-key set GPUI's modifier state implies. The left key stands for either side.
pub fn modifier_codes(modifiers: &gpui::Modifiers) -> impl Iterator<Item = String> {
    [(modifiers.control, "ControlLeft"), (modifiers.alt, "AltLeft"), (modifiers.shift, "ShiftLeft"), (modifiers.platform, "MetaLeft")]
        .into_iter()
        .filter_map(|(down, code)| down.then(|| code.to_string()))
}

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Talk,
    Whisper,
    Mute,
    Unmute,
    ToggleMute,
    Deafen,
    Undeafen,
    ToggleDeafen,
    GoAfk,
    ReturnFromAfk,
    ToggleAfk,
    /// Leaves the voice channel. The web client has no equivalent yet.
    LeaveVoice,
}

impl Action {
    pub const VOICE: [Action; 10] = [
        Action::Mute,
        Action::Unmute,
        Action::ToggleMute,
        Action::Deafen,
        Action::Undeafen,
        Action::ToggleDeafen,
        Action::GoAfk,
        Action::ReturnFromAfk,
        Action::ToggleAfk,
        Action::LeaveVoice,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::Talk => t("shortcuts.talkShortcut"),
            Action::Whisper => t("shortcuts.whisperShortcut"),
            Action::Mute => t("shortcuts.actions.mute"),
            Action::Unmute => t("shortcuts.actions.unmute"),
            Action::ToggleMute => t("shortcuts.actions.toggleMute"),
            Action::Deafen => t("shortcuts.actions.deafen"),
            Action::Undeafen => t("shortcuts.actions.undeafen"),
            Action::ToggleDeafen => t("shortcuts.actions.toggleDeafen"),
            Action::GoAfk => t("shortcuts.actions.goAfk"),
            Action::ReturnFromAfk => t("shortcuts.actions.returnFromAfk"),
            Action::ToggleAfk => t("shortcuts.actions.toggleAfk"),
            Action::LeaveVoice => t("native.shortcuts.actions.leaveVoice"),
        }
    }

    /// The Voice controls card's groups: icon, title and actions.
    pub fn groups() -> [(&'static str, &'static str, &'static [Action]); 4] {
        [
            ("mic", t("shortcuts.groups.microphone"), &[Action::Mute, Action::Unmute, Action::ToggleMute]),
            ("headphones", t("shortcuts.groups.playback"), &[Action::Deafen, Action::Undeafen, Action::ToggleDeafen]),
            ("moon", t("shortcuts.groups.away"), &[Action::GoAfk, Action::ReturnFromAfk, Action::ToggleAfk]),
            ("phone-off", t("native.shortcuts.groups.channel"), &[Action::LeaveVoice]),
        ]
    }
}

/// The saved shortcuts. The talk shortcut always has a binding; the rest may be unset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcuts {
    pub whisper: Option<Shortcut>,
    pub voice: BTreeMap<Action, Shortcut>,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Shortcuts { whisper: Some(Shortcut::default_whisper()), voice: BTreeMap::new() }
    }
}

/// Turns changes in the set of held keys into presses and releases of shortcuts. Like a key press
/// in the window, a shortcut presses only as its key goes down, not when a modifier lifts while
/// the key is already held.
#[derive(Default)]
pub struct Tracker {
    shortcuts: HashMap<Action, (Shortcut, bool)>,
    held: HashSet<String>,
}

impl Tracker {
    /// Replaces the watched shortcuts, releasing any that were pressed and are gone or changed.
    pub fn set(&mut self, shortcuts: impl IntoIterator<Item = (Action, Shortcut)>) -> Vec<(Action, bool)> {
        let next: HashMap<Action, Shortcut> = shortcuts.into_iter().collect();
        let mut released = Vec::new();
        for (action, (shortcut, active)) in &self.shortcuts {
            if *active && next.get(action) != Some(shortcut) {
                released.push((*action, false));
            }
        }
        self.shortcuts = next
            .into_iter()
            .map(|(action, shortcut)| {
                let active = self.shortcuts.get(&action).is_some_and(|(old, active)| *active && *old == shortcut);
                (action, (shortcut, active))
            })
            .collect();
        released
    }

    pub fn update(&mut self, held: HashSet<String>) -> Vec<(Action, bool)> {
        let before = std::mem::replace(&mut self.held, held);
        let mut changes = Vec::new();
        for (action, (shortcut, active)) in &mut self.shortcuts {
            if !*active && !before.contains(&shortcut.key) && shortcut.pressed_by(&self.held) {
                *active = true;
                changes.push((*action, true));
            } else if *active && !shortcut.held_by(&self.held) {
                *active = false;
                changes.push((*action, false));
            }
        }
        changes.sort();
        changes
    }

    pub fn held(&self) -> &HashSet<String> {
        &self.held
    }

    pub fn release_all(&mut self) -> Vec<(Action, bool)> {
        self.update(HashSet::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(codes: &[&str]) -> HashSet<String> {
        codes.iter().map(|code| code.to_string()).collect()
    }

    #[test]
    fn parses_like_electron() {
        assert_eq!(Shortcut::parse("Control+Shift+KeyL").unwrap().label(), "Ctrl + Shift + L");
        assert_eq!(Shortcut::parse("ControlRight").unwrap().label(), "Right Ctrl");
        assert_eq!(Shortcut::parse("Mouse4").unwrap().label(), "Mouse 4");
        assert_eq!(Shortcut::parse("Alt+KeyV").unwrap(), Shortcut::default_talk());
        assert!(Shortcut::parse("Control+Alt+Shift+KeyL").is_none());
        assert!(Shortcut::parse("Control+Control+KeyL").is_none());
        assert!(Shortcut::parse("Control+ShiftLeft").is_none());
        assert!(Shortcut::parse("KeyÄ").is_none());
        assert_eq!(Shortcut::parse("F13").unwrap().to_string(), "F13");
    }

    #[test]
    fn reads_legacy_talk_shortcuts() {
        let shortcut: Shortcut = serde_json::from_str(r#"{"key":"v","alt":true}"#).unwrap();
        assert_eq!(shortcut, Shortcut::default_talk());
        let shortcut: Shortcut = serde_json::from_str(r#""Control+F8""#).unwrap();
        assert_eq!(shortcut.label(), "Ctrl + F8");
        assert_eq!(serde_json::to_string(&shortcut).unwrap(), r#""Control+F8""#);
    }

    #[test]
    fn maps_gpui_keystrokes() {
        let keystroke = gpui::Keystroke::parse("alt-v").unwrap();
        assert_eq!(from_keystroke(&keystroke), Some(Shortcut::default_talk()));
        assert_eq!(from_keystroke(&gpui::Keystroke::parse("ctrl-shift-f8").unwrap()).unwrap().to_string(), "Control+Shift+F8");
        assert!(from_keystroke(&gpui::Keystroke::parse("ctrl-alt-shift-v").unwrap()).is_none());
        assert!(Shortcut::parse("KeyV").unwrap().types_text());
        assert!(!Shortcut::default_talk().types_text());
    }

    #[test]
    fn tracks_presses_and_releases() {
        let mut tracker = Tracker::default();
        tracker.set([(Action::Talk, Shortcut::default_talk()), (Action::Mute, Shortcut::parse("ControlRight").unwrap())]);
        assert_eq!(tracker.update(set(&["AltLeft"])), vec![]);
        assert_eq!(tracker.update(set(&["AltLeft", "KeyV"])), vec![(Action::Talk, true)]);
        // Releasing the modifier releases the shortcut; pressing it again doesn't re-press.
        assert_eq!(tracker.update(set(&["KeyV"])), vec![(Action::Talk, false)]);
        assert_eq!(tracker.update(set(&["AltRight", "KeyV"])), vec![]);
        // An extra modifier blocks it.
        tracker.update(set(&[]));
        assert_eq!(tracker.update(set(&["AltLeft", "ShiftLeft", "KeyV"])), vec![]);
        tracker.update(set(&[]));
        // A side modifier on its own.
        assert_eq!(tracker.update(set(&["ControlRight"])), vec![(Action::Mute, true)]);
        assert_eq!(tracker.update(set(&[])), vec![(Action::Mute, false)]);
        assert_eq!(tracker.update(set(&["ControlLeft"])), vec![]);
    }
}
