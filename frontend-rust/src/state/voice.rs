//! Voice for live sessions, or a stand-in that reports voice as unavailable when the client is
//! built without the `voice` feature.

#[cfg(feature = "voice")]
pub use korero_voice::{AudioBackend, AudioSettings, Voice, VoiceMode, VoiceSettings, VoiceStatus};

pub const AVAILABLE: bool = cfg!(feature = "voice");

#[cfg(not(feature = "voice"))]
mod unavailable {
    use korero_client::{Event, SessionHandle, SessionView};

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AudioSettings {
        pub echo_cancellation: bool,
        pub noise_suppression: bool,
        pub auto_gain_control: bool,
        pub high_pass_filter: bool,
    }

    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct VoiceSettings {
        pub audio: AudioSettings,
    }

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
        pub async fn close(self) {}
    }
}

#[cfg(not(feature = "voice"))]
pub use unavailable::*;
