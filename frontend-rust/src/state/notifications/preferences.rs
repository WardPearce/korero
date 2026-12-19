use crate::i18n::t;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const MAX_SPOKEN_PHRASE: usize = 160;
pub const MAX_VOLUME: u32 = 200;
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.;

// The event names, recorded Kokoro clips and (through the locale) labels and phrases come from
// the web frontend.
macro_rules! sounds {
    ($($variant:ident, $name:literal;)*) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
        #[serde(rename_all = "camelCase")]
        pub enum Sound { $($variant,)* }

        impl Sound {
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => t(concat!("settings.notifications.customSounds.sounds.", $name)),)* }
            }

            pub fn phrase(self) -> &'static str {
                match self { $(Self::$variant => t(concat!("speech.events.", $name)),)* }
            }

            pub fn recording(self) -> &'static [u8] {
                match self {
                    $(Self::$variant => include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"), "/../frontend/src/lib/speech/clips/", $name, ".mp3"
                    )),)*
                }
            }
        }
    };
}

sounds! {
    Message, "message";
    DirectMessage, "directMessage";
    Mention, "mention";
    Poke, "poke";
    Connect, "connect";
    Disconnect, "disconnect";
    Channel, "channel";
    MemberJoined, "memberJoined";
    MemberLeft, "memberLeft";
    Mute, "mute";
    Unmute, "unmute";
    Deafen, "deafen";
    Undeafen, "undeafen";
    Afk, "afk";
    Back, "back";
    ScreenShareStart, "screenShareStart";
    ScreenShareStop, "screenShareStop";
    ScreenShareViewerJoined, "screenShareViewerJoined";
    ScreenShareViewerLeft, "screenShareViewerLeft";
    CameraStart, "cameraStart";
    CameraStop, "cameraStop";
    TalkRequest, "talkRequest";
}

impl Sound {
    pub fn kind(self) -> Option<NotificationKind> {
        match self {
            Self::Poke => Some(NotificationKind::Pokes),
            Self::Mention => Some(NotificationKind::Mentions),
            Self::DirectMessage => Some(NotificationKind::DirectMessages),
            _ => None,
        }
    }

    pub fn is_placeholder(self) -> bool {
        !cfg!(feature = "screen-share") && matches!(self, Self::ScreenShareViewerJoined | Self::ScreenShareViewerLeft)
    }

    fn tone_by_default(self) -> bool {
        matches!(self, Self::Message | Self::DirectMessage)
    }
}

#[derive(Clone, Copy)]
pub enum NotificationKind {
    Pokes,
    Mentions,
    DirectMessages,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct KindPreferences {
    pub enabled: bool,
    pub sound: bool,
    pub system: bool,
}

impl Default for KindPreferences {
    fn default() -> Self {
        Self { enabled: true, sound: true, system: true }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SoundSource {
    Spoken,
    BuiltIn,
    CustomTone,
    File,
}

impl SoundSource {
    pub const ALL: [Self; 4] = [Self::Spoken, Self::BuiltIn, Self::CustomTone, Self::File];

    pub fn label(self) -> &'static str {
        match self {
            Self::Spoken => t("native.state.notifications.preferences.spoken"),
            Self::BuiltIn => t("native.state.notifications.preferences.builtInSound"),
            Self::CustomTone => t("native.state.notifications.preferences.customToneCue"),
            Self::File => t("native.state.notifications.preferences.mp3File"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoundStyle {
    Spoken,
    Tones,
    Mixed,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SoundPreferences {
    pub disabled: bool,
    pub source: Option<SoundSource>,
    pub phrase: String,
    pub cue: Option<String>,
    pub file_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutedPoker {
    pub server_id: String,
    pub account_id: String,
    pub display_name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SpeechPreferences {
    pub enabled: bool,
    pub voice: usize,
    pub speed: f32,
    pub read_pokes: bool,
}

impl Default for SpeechPreferences {
    fn default() -> Self {
        Self { enabled: false, voice: 0, speed: 1., read_pokes: false }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    pub previews: bool,
    pub volume: u32,
    pub pokes: KindPreferences,
    pub mentions: KindPreferences,
    pub direct_messages: KindPreferences,
    pub muted_pokers: Vec<MutedPoker>,
    pub sounds: BTreeMap<Sound, SoundPreferences>,
    pub speech: SpeechPreferences,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            previews: false,
            volume: 100,
            pokes: KindPreferences::default(),
            mentions: KindPreferences::default(),
            direct_messages: KindPreferences::default(),
            muted_pokers: Vec::new(),
            sounds: BTreeMap::new(),
            speech: SpeechPreferences::default(),
        }
    }
}

impl Preferences {
    pub fn kind(&self, kind: NotificationKind) -> KindPreferences {
        match kind {
            NotificationKind::Pokes => self.pokes,
            NotificationKind::Mentions => self.mentions,
            NotificationKind::DirectMessages => self.direct_messages,
        }
    }

    pub fn kind_mut(&mut self, kind: NotificationKind) -> &mut KindPreferences {
        match kind {
            NotificationKind::Pokes => &mut self.pokes,
            NotificationKind::Mentions => &mut self.mentions,
            NotificationKind::DirectMessages => &mut self.direct_messages,
        }
    }

    pub fn source(&self, sound: Sound) -> SoundSource {
        let settings = self.sounds.get(&sound);
        if let Some(source) = settings.and_then(|settings| settings.source) {
            source
        } else if settings.is_some_and(|settings| settings.cue.is_some()) {
            SoundSource::CustomTone
        } else if sound.tone_by_default() {
            SoundSource::BuiltIn
        } else {
            SoundSource::Spoken
        }
    }

    pub fn style(&self) -> SoundStyle {
        if Sound::ALL.iter().all(|&sound| sound.tone_by_default() || self.source(sound) == SoundSource::Spoken) {
            SoundStyle::Spoken
        } else if Sound::ALL.iter().all(|&sound| matches!(self.source(sound), SoundSource::BuiltIn | SoundSource::CustomTone)) {
            SoundStyle::Tones
        } else {
            SoundStyle::Mixed
        }
    }

    pub fn set_style(&mut self, style: SoundStyle) {
        for &sound in Sound::ALL {
            let settings = self.sounds.entry(sound).or_default();
            match style {
                SoundStyle::Spoken if !sound.tone_by_default() => settings.source = Some(SoundSource::Spoken),
                SoundStyle::Tones => {
                    settings.source = Some(if settings.cue.is_some() { SoundSource::CustomTone } else { SoundSource::BuiltIn });
                }
                _ => {}
            }
        }
    }

    pub fn volume_test_sound(&self) -> Sound {
        let spoken = self.style() == SoundStyle::Spoken;
        let preferred = if spoken { Sound::MemberJoined } else { Sound::Message };
        std::iter::once(preferred)
            .chain(Sound::ALL.iter().copied())
            .find(|&sound| (self.source(sound) == SoundSource::Spoken) == spoken)
            .unwrap_or(preferred)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_presets_preserve_message_sources_and_custom_cues() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.style(), SoundStyle::Spoken);
        assert_eq!(prefs.source(Sound::DirectMessage), SoundSource::BuiltIn);
        assert!(!prefs.previews);
        assert!(!prefs.speech.enabled);

        prefs.sounds.entry(Sound::Message).or_default().source = Some(SoundSource::File);
        let cue = prefs.sounds.entry(Sound::Mute).or_default();
        cue.cue = Some(super::super::tone::builtin(Sound::Mute).to_owned());
        cue.disabled = true;
        assert_eq!(prefs.style(), SoundStyle::Mixed);
        prefs.set_style(SoundStyle::Spoken);
        assert_eq!(prefs.source(Sound::Message), SoundSource::File);
        prefs.set_style(SoundStyle::Tones);
        assert_eq!(prefs.style(), SoundStyle::Tones);
        assert_eq!(prefs.source(Sound::Mute), SoundSource::CustomTone);
        assert!(prefs.sounds[&Sound::Mute].disabled);
    }
}
