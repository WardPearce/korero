//! The cxx bridge to `cxx/engine.hpp`. Use [`crate::MediaEngine`] instead.

#[cxx::bridge(namespace = "korero_media")]
pub(crate) mod bridge {
    /// WebRTC audio processing for the microphone.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct AudioSettings {
        echo_cancellation: bool,
        noise_suppression: bool,
        auto_gain_control: bool,
        high_pass_filter: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct DeviceInfo {
        name: String,
        id: String,
    }

    extern "Rust" {
        type Callbacks;
        fn connect(self: &Callbacks, request: u64, transport_id: &str, dtls_parameters: &str);
        fn produce(self: &Callbacks, request: u64, transport_id: &str, kind: &str, rtp_parameters: &str);
        fn connection_state(self: &Callbacks, transport_id: &str, state: &str);
    }

    unsafe extern "C++" {
        include!("korero-media/cxx/engine.hpp");

        type Engine;
        type Responder;

        fn new_engine(callbacks: Box<Callbacks>, synthetic: bool) -> Result<UniquePtr<Engine>>;
        fn responder(self: &Engine) -> SharedPtr<Responder>;

        fn load(self: Pin<&mut Engine>, router_rtp_capabilities: &str) -> Result<String>;
        fn can_produce_audio(self: &Engine) -> bool;

        fn create_transport(self: Pin<&mut Engine>, send: bool, options: &str) -> Result<()>;
        fn close_transport(self: Pin<&mut Engine>, send: bool);
        fn transport_stats(self: &Engine, send: bool) -> Result<String>;
        fn restart_ice(self: Pin<&mut Engine>, send: bool, ice_parameters: &str) -> Result<()>;

        fn produce_audio(self: Pin<&mut Engine>, settings: &AudioSettings, max_bitrate: u32) -> Result<String>;
        fn set_max_bitrate(self: Pin<&mut Engine>, max_bitrate: u32) -> Result<()>;
        fn set_sending(self: Pin<&mut Engine>, enabled: bool);
        fn consume(self: Pin<&mut Engine>, options: &str, volume: f64) -> Result<()>;
        fn close_consumer(self: Pin<&mut Engine>, producer_id: &str);
        fn set_volume(self: Pin<&mut Engine>, producer_id: &str, volume: f64);
        fn consumer_stats(self: &Engine, producer_id: &str) -> Result<String>;

        fn audio_devices(self: &Engine, input: bool) -> Vec<DeviceInfo>;
        fn select_audio_device(self: Pin<&mut Engine>, input: bool, index: i32) -> Result<()>;
        fn take_input_level(self: &Engine) -> f32;
        fn take_output_level(self: &Engine) -> f32;

        fn resolve_connect(self: &Responder, request: u64, error: &str);
        fn resolve_produce(self: &Responder, request: u64, producer_id: &str, error: &str);
        fn fail_all(self: &Responder, error: &str);
    }
}

// SAFETY: Responder guards its state with a mutex and is built to be answered from any thread.
unsafe impl Send for bridge::Responder {}
unsafe impl Sync for bridge::Responder {}

pub(crate) use crate::Callbacks;
