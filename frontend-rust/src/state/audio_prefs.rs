//! Audio preferences, saved in the profile: `AudioPreferences` and `defaultAudio` in
//! `frontend/src/lib/preferences.ts`, with the same names and defaults.

use serde::{Deserialize, Serialize};

/// When the microphone transmits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputMode {
    #[default]
    Automatic,
    Open,
    Activity,
    PushToTalk,
    ToggleToTalk,
}

impl InputMode {
    pub const ALL: [InputMode; 5] = [InputMode::Automatic, InputMode::Open, InputMode::Activity, InputMode::PushToTalk, InputMode::ToggleToTalk];

    pub fn label(self) -> &'static str {
        match self {
            InputMode::Automatic => "Automatic voice activation (Recommended)",
            InputMode::Open => "Open microphone",
            InputMode::Activity => "Voice activity",
            InputMode::PushToTalk => "Push-to-talk",
            InputMode::ToggleToTalk => "Toggle-to-talk",
        }
    }

    /// Push-to-talk and toggle-to-talk need the talk shortcut.
    pub fn uses_talk_key(self) -> bool {
        matches!(self, InputMode::PushToTalk | InputMode::ToggleToTalk)
    }
}

/// A key plus modifiers. `key` is GPUI's key name: a letter, a digit, `f1`–`f24` or `space`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TalkShortcut {
    pub key: String,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub shift: bool,
    /// Super on Linux, Command on macOS.
    #[serde(default)]
    pub platform: bool,
}

impl Default for TalkShortcut {
    /// Alt + V, as in the web client.
    fn default() -> Self {
        TalkShortcut { key: "v".into(), alt: true, ctrl: false, shift: false, platform: false }
    }
}

impl TalkShortcut {
    /// The shortcut a keystroke would set, if its key can be a talk shortcut
    /// (`shortcutFromEvent`: letters, digits, F1–F24 and Space).
    pub fn from_keystroke(keystroke: &gpui::Keystroke) -> Option<TalkShortcut> {
        let key = keystroke.key.as_str();
        let supported = (key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()))
            || key == "space"
            || key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
        let modifiers = &keystroke.modifiers;
        supported.then(|| TalkShortcut {
            key: key.to_ascii_lowercase(),
            alt: modifiers.alt,
            ctrl: modifiers.control,
            shift: modifiers.shift,
            platform: modifiers.platform,
        })
    }

    pub fn matches(&self, keystroke: &gpui::Keystroke) -> bool {
        TalkShortcut::from_keystroke(keystroke).as_ref() == Some(self)
    }

    /// Without Ctrl, Alt, Super or a function key, the shortcut would type into text fields.
    pub fn types_text(&self) -> bool {
        !self.alt && !self.ctrl && !self.platform && !(self.key.starts_with('f') && self.key.len() > 1)
    }

    /// `talkShortcutLabel`: "Ctrl + Alt + V".
    pub fn label(&self) -> String {
        let key = match self.key.as_str() {
            "space" => "Space".to_owned(),
            key => key.to_ascii_uppercase(),
        };
        [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.platform, "Super")]
            .into_iter()
            .filter_map(|(held, name)| held.then(|| name.to_owned()))
            .chain([key])
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioPreferences {
    /// Microphone device name; empty for the system default.
    pub input: String,
    /// Playback device name; empty for the system default.
    pub output: String,
    /// 0–100%.
    pub input_level: u32,
    /// 0–100%.
    pub output_level: u32,
    pub transmit_mode: InputMode,
    pub talk_shortcut: TalkShortcut,
    /// Voice activity opens above this peak, 1–100%.
    pub activity_threshold: u32,
    pub activity_hold_ms: u32,
    pub noise_gate: bool,
    pub gate_threshold_db: i32,
    pub gate_attenuation_db: u32,
    pub gate_hold_ms: u32,
    pub noise_suppression: bool,
    pub automatic_gain: bool,
    pub echo_cancellation: bool,
}

impl Default for AudioPreferences {
    fn default() -> Self {
        AudioPreferences {
            input: String::new(),
            output: String::new(),
            input_level: 100,
            output_level: 100,
            transmit_mode: InputMode::Automatic,
            talk_shortcut: TalkShortcut::default(),
            activity_threshold: 8,
            activity_hold_ms: 250,
            noise_gate: false,
            gate_threshold_db: -45,
            gate_attenuation_db: 30,
            gate_hold_ms: 150,
            noise_suppression: true,
            automatic_gain: true,
            echo_cancellation: true,
        }
    }
}

/// The highest per-person volume, as a percentage (`maxMemberVolume`).
pub const MAX_MEMBER_VOLUME: u32 = 400;

#[cfg(test)]
mod tests {
    use super::*;

    fn keystroke(text: &str) -> gpui::Keystroke {
        gpui::Keystroke::parse(text).unwrap()
    }

    #[test]
    fn talk_shortcuts_follow_the_web_client() {
        let shortcut = TalkShortcut::from_keystroke(&keystroke("alt-v")).unwrap();
        assert_eq!(shortcut, TalkShortcut::default());
        assert_eq!(shortcut.label(), "Alt + V");
        assert!(shortcut.matches(&keystroke("alt-v")));
        assert!(!shortcut.matches(&keystroke("v")));
        assert!(!shortcut.types_text());
        assert!(TalkShortcut::from_keystroke(&keystroke("v")).unwrap().types_text());
        assert!(!TalkShortcut::from_keystroke(&keystroke("f8")).unwrap().types_text());
        assert_eq!(TalkShortcut::from_keystroke(&keystroke("ctrl-space")).unwrap().label(), "Ctrl + Space");
        assert!(TalkShortcut::from_keystroke(&keystroke("escape")).is_none());
        assert!(TalkShortcut::from_keystroke(&keystroke("f25")).is_none());
    }

    #[test]
    fn missing_fields_take_the_defaults() {
        let prefs: AudioPreferences = serde_json::from_str(r#"{"transmitMode":"pushToTalk","inputLevel":60}"#).unwrap();
        assert_eq!(prefs.transmit_mode, InputMode::PushToTalk);
        assert_eq!(prefs.input_level, 60);
        assert_eq!(prefs.activity_threshold, 8);
        assert!(prefs.noise_suppression);
    }
}
