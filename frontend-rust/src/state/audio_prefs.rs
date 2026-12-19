//! Audio preferences, saved in the profile: `AudioPreferences` and `defaultAudio` in
//! `frontend/src/lib/preferences.ts`, with the same names and defaults.

use crate::i18n::t;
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
            InputMode::Automatic => t("settings.audio.modes.automatic"),
            InputMode::Open => t("native.state.audioPrefs.openMicrophone"),
            InputMode::Activity => t("native.state.audioPrefs.voiceActivity"),
            InputMode::PushToTalk => t("native.state.audioPrefs.pushToTalk"),
            InputMode::ToggleToTalk => t("native.state.audioPrefs.toggleToTalk"),
        }
    }

    /// Push-to-talk and toggle-to-talk need the talk shortcut.
    pub fn uses_talk_key(self) -> bool {
        matches!(self, InputMode::PushToTalk | InputMode::ToggleToTalk)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioPreferences {
    /// Microphone device name or Windows endpoint ID. Empty selects the system default.
    pub input: String,
    /// Playback device name or Windows endpoint ID. Empty selects the system default.
    pub output: String,
    /// 0–100%.
    pub input_level: u32,
    /// 0–100%.
    pub output_level: u32,
    pub transmit_mode: InputMode,
    pub talk_shortcut: super::shortcuts::Shortcut,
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
            talk_shortcut: super::shortcuts::Shortcut::default_talk(),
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


    #[test]
    fn missing_fields_take_the_defaults() {
        let prefs: AudioPreferences = serde_json::from_str(r#"{"transmitMode":"pushToTalk","inputLevel":60}"#).unwrap();
        assert_eq!(prefs.transmit_mode, InputMode::PushToTalk);
        assert_eq!(prefs.input_level, 60);
        assert_eq!(prefs.activity_threshold, 8);
        assert!(prefs.noise_suppression);
    }
}
