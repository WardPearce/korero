//! Voice for live sessions, or a stand-in that reports voice as unavailable when the client is
//! built without the `voice` feature. Either way the UI sees the same names.

#[derive(Clone)]
pub struct AudioDevice {
    pub name: String,
    pub value: String,
}

/// What the microphone preview reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PreviewState {
    /// Speech is getting through the input mode.
    pub speaking: bool,
    /// The input mode lets the microphone through.
    pub open: bool,
    /// Raw microphone peak since the last read, 0..1.
    pub level: f32,
}

#[cfg(all(feature = "voice", any(target_os = "linux", target_os = "macos", all(windows, target_arch = "x86_64", target_env = "msvc"))))]
mod platform {
    use std::collections::HashMap;

    pub use korero_voice::{Voice, VoiceMode, VoiceSettings, VoiceStatus};
    use korero_voice::{AudioBackend, AudioSettings, TransmitConfig, TransmitMode};

    use super::super::audio_prefs::{AudioPreferences, InputMode};
    use super::{AudioDevice, PreviewState};

    pub const AVAILABLE: bool = true;

    /// KORERO_GPUI_AUDIO=synthetic swaps the sound card for a test tone and a silent output, to
    /// try voice without a microphone or speakers.
    fn backend() -> AudioBackend {
        if std::env::var("KORERO_GPUI_AUDIO").as_deref() == Ok("synthetic") {
            AudioBackend::Synthetic
        } else {
            AudioBackend::Platform
        }
    }

    fn device(value: &str) -> Option<String> {
        (!value.is_empty()).then(|| value.to_owned())
    }

    fn transmit(prefs: &AudioPreferences) -> TransmitConfig {
        TransmitConfig {
            mode: match prefs.transmit_mode {
                InputMode::Automatic => TransmitMode::Automatic,
                InputMode::Open => TransmitMode::Open,
                InputMode::Activity => TransmitMode::Activity,
                InputMode::PushToTalk => TransmitMode::PushToTalk,
                InputMode::ToggleToTalk => TransmitMode::ToggleToTalk,
            },
            input_level: prefs.input_level.min(100) as f32 / 100.,
            activity_threshold: prefs.activity_threshold.clamp(1, 100) as f32 / 100.,
            activity_hold_ms: prefs.activity_hold_ms,
            noise_gate: prefs.noise_gate,
            gate_threshold_db: prefs.gate_threshold_db as f32,
            gate_attenuation_db: prefs.gate_attenuation_db as f32,
            gate_hold_ms: prefs.gate_hold_ms,
        }
    }

    /// The voice settings for one server: the Audio page plus that server's member volumes
    /// (percentages by account ID).
    pub fn voice_settings(prefs: &AudioPreferences, volumes: &HashMap<String, u32>) -> VoiceSettings {
        VoiceSettings {
            backend: backend(),
            audio: AudioSettings {
                echo_cancellation: prefs.echo_cancellation,
                noise_suppression: prefs.noise_suppression,
                auto_gain_control: prefs.automatic_gain,
                high_pass_filter: true,
            },
            input_device: device(&prefs.input),
            output_device: device(&prefs.output),
            transmit: transmit(prefs),
            output_level: prefs.output_level.min(100) as f64 / 100.,
            volumes: volumes.iter().map(|(account, percent)| (account.clone(), *percent as f64 / 100.)).collect(),
        }
    }

    /// Device choices for the Audio page. Opens the audio layer, so call it off the UI thread.
    pub fn list_devices(input: bool) -> Vec<AudioDevice> {
        let backend = backend();
        // The Unix layers put a default alias at index zero. Core Audio lists actual endpoints.
        let skip_default = !cfg!(windows) && backend == AudioBackend::Platform;
        korero_voice::audio_devices(backend, input).into_iter()
            .filter(|device| !skip_default || device.index != 0)
            .map(|device| AudioDevice { value: device.preference().to_owned(), name: device.name })
            .collect()
    }

    /// "Listen to microphone".
    pub struct MicrophonePreview(korero_voice::Monitor);

    impl MicrophonePreview {
        /// Opens the microphone and playback. Blocks, so call it off the UI thread. The preview
        /// plays what a call would send, without echo cancellation, which would remove it.
        pub fn start(prefs: &AudioPreferences) -> Result<MicrophonePreview, String> {
            let monitor = korero_voice::Monitor::start(backend(), transmit(prefs), device(&prefs.input).as_deref(), device(&prefs.output).as_deref())
                .map_err(|error| error.to_string())?;
            Ok(MicrophonePreview(monitor))
        }

        pub fn configure(&self, prefs: &AudioPreferences) {
            self.0.set_transmit_config(transmit(prefs));
        }

        pub fn set_talking(&self, talking: bool) {
            self.0.set_talking(talking);
        }

        pub fn take_state(&self) -> PreviewState {
            let state = self.0.take_transmit_state();
            PreviewState { speaking: state.speaking, open: state.open, level: state.level }
        }
    }
}

#[cfg(not(all(feature = "voice", any(target_os = "linux", target_os = "macos", all(windows, target_arch = "x86_64", target_env = "msvc")))))]
mod platform {
    use std::collections::HashMap;

    use korero_client::{Event, SessionHandle, SessionView};

    use crate::i18n::t;

    use super::super::audio_prefs::AudioPreferences;
    use super::{AudioDevice, PreviewState};

    pub const AVAILABLE: bool = false;

    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct VoiceSettings;

    #[allow(dead_code)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum VoiceMode {
        Idle,
        Active,
        Muted,
        Deafened,
        Error,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct VoiceStatus {
        pub channel_id: Option<String>,
        pub mode: VoiceMode,
        pub error: Option<String>,
        pub transmitting: bool,
    }

    pub struct Voice;

    impl Voice {
        pub fn start(_: SessionHandle, _: VoiceSettings, _: impl Fn(VoiceStatus) + Send + Sync + 'static) -> Voice {
            Voice
        }
        pub fn view(&self, _: &SessionView) {}
        pub fn event(&self, _: u64, _: &Event) {}
        pub fn configure(&self, _: VoiceSettings) {}
        pub fn set_volume(&self, _: &str, _: f64) {}
        pub fn set_talking(&self, _: bool) {}
        pub async fn close(self) {}
    }

    pub fn voice_settings(_: &AudioPreferences, _: &HashMap<String, u32>) -> VoiceSettings {
        VoiceSettings
    }

    pub fn list_devices(_: bool) -> Vec<AudioDevice> {
        Vec::new()
    }

    pub struct MicrophonePreview;

    impl MicrophonePreview {
        pub fn start(_: &AudioPreferences) -> Result<MicrophonePreview, String> {
            Err(t("native.state.voice.thisBuildHasNoVoice").into())
        }
        pub fn configure(&self, _: &AudioPreferences) {}
        pub fn set_talking(&self, _: bool) {}
        pub fn take_state(&self) -> PreviewState {
            PreviewState::default()
        }
    }
}

pub use platform::*;

/// A volume percentage as a gain, for `Voice::set_volume`.
pub fn gain(percent: u32) -> f64 {
    percent as f64 / 100.
}
