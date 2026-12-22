//! Native voice for Korero.chat: libmediasoupclient on libwebrtc, behind a small async API.
//!
//! [`MediaEngine`] runs one mediasoup device on its own thread with WebRTC's network, worker and
//! signalling threads behind it, so no media work happens on the caller's thread. It knows
//! nothing about the server: the caller does the signalling and answers the [`Signal`]s the
//! engine raises when a transport needs to connect or a producer needs a server ID.
//!
//! The engine holds at most one send and one receive transport, like the web client's voice.

mod ffi;

use std::pin::Pin;
use std::sync::{mpsc, Arc, OnceLock};
use std::thread::JoinHandle;

use cxx::{SharedPtr, UniquePtr};
use futures::channel::oneshot;
use serde_json::Value;

pub use ffi::bridge::{AudioSettings, DeviceInfo, TransmitConfig, TransmitMode, TransmitState};
use ffi::bridge::{Engine, Responder};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum MediaError {
    #[error("{0}")]
    Engine(String),
    #[error("The voice engine has stopped.")]
    Stopped,
}

pub type Result<T> = std::result::Result<T, MediaError>;

impl From<cxx::Exception> for MediaError {
    fn from(error: cxx::Exception) -> Self {
        MediaError::Engine(error.what().to_owned())
    }
}

impl Default for AudioSettings {
    fn default() -> Self {
        AudioSettings { echo_cancellation: true, noise_suppression: true, auto_gain_control: true, high_pass_filter: true }
    }
}

impl Default for TransmitConfig {
    /// The web client's defaults (`defaultAudio`).
    fn default() -> Self {
        TransmitConfig {
            mode: TransmitMode::Automatic,
            input_level: 1.0,
            activity_threshold: 0.08,
            activity_hold_ms: 250,
            noise_gate: false,
            gate_threshold_db: -45.0,
            gate_attenuation_db: 30.0,
            gate_hold_ms: 150,
        }
    }
}

impl TransmitConfig {
    /// Sends the microphone as it is, for tests.
    pub fn open() -> Self {
        TransmitConfig { mode: TransmitMode::Open, ..TransmitConfig::default() }
    }
}

/// Which way a transport carries media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Send,
    Receive,
}

impl Direction {
    fn is_send(self) -> bool {
        self == Direction::Send
    }
}

/// Something the engine needs from the server. Answer every `Connect` and `Produce`: the media
/// thread waits for the reply. A reply dropped unanswered is sent as a failure.
#[derive(Debug)]
pub enum Signal {
    /// Send `media.transport.connect` with these DTLS parameters.
    Connect { transport_id: String, dtls_parameters: Value, reply: Reply<()> },
    /// Send `media.producer.create`, then reply with the producer's ID.
    Produce { transport_id: String, kind: String, rtp_parameters: Value, reply: Reply<String> },
    /// A transport's ICE/DTLS connection state, as in `RTCPeerConnection.connectionState`.
    ConnectionState { transport_id: String, state: String },
}

/// Answers one [`Signal`].
pub struct Reply<T: ReplyKind> {
    responder: SharedPtr<Responder>,
    request: u64,
    answered: bool,
    _kind: std::marker::PhantomData<T>,
}

impl<T: ReplyKind> std::fmt::Debug for Reply<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reply").field("request", &self.request).finish()
    }
}

pub trait ReplyKind {
    #[doc(hidden)]
    fn resolve(responder: &Responder, request: u64, result: std::result::Result<&Self, &str>);
}

impl ReplyKind for () {
    fn resolve(responder: &Responder, request: u64, result: std::result::Result<&(), &str>) {
        responder.resolve_connect(request, result.err().unwrap_or(""));
    }
}

impl ReplyKind for String {
    fn resolve(responder: &Responder, request: u64, result: std::result::Result<&String, &str>) {
        match result {
            Ok(id) => responder.resolve_produce(request, id, ""),
            Err(error) => responder.resolve_produce(request, "", error),
        }
    }
}

impl<T: ReplyKind> Reply<T> {
    pub fn send(mut self, result: std::result::Result<T, String>) {
        self.answered = true;
        let error = result.as_ref().err().map(|e| if e.is_empty() { "Request failed." } else { e.as_str() });
        if let Some(responder) = self.responder.as_ref() {
            T::resolve(responder, self.request, result.as_ref().map_err(|_| error.unwrap()));
        }
    }
}

impl<T: ReplyKind> Drop for Reply<T> {
    fn drop(&mut self) {
        if !self.answered {
            if let Some(responder) = self.responder.as_ref() {
                T::resolve(responder, self.request, Err("The request was abandoned."));
            }
        }
    }
}

// SAFETY: Responder is thread-safe (see ffi.rs), and SharedPtr only shares it.
unsafe impl<T: ReplyKind> Send for Reply<T> {}

type SignalHandler = Arc<dyn Fn(Signal) + Send + Sync>;

/// Rust side of the engine's callbacks; C++ calls these on the media and signalling threads.
pub(crate) struct Callbacks {
    handler: SignalHandler,
    responder: Arc<OnceLock<SharedPtr<Responder>>>,
}

impl Callbacks {
    fn reply<T: ReplyKind>(&self, request: u64) -> Reply<T> {
        let responder = self.responder.get().cloned().unwrap_or_else(SharedPtr::null);
        Reply { responder, request, answered: false, _kind: std::marker::PhantomData }
    }

    fn connect(&self, request: u64, transport_id: &str, dtls_parameters: &str) {
        let dtls_parameters = serde_json::from_str(dtls_parameters).unwrap_or(Value::Null);
        (self.handler)(Signal::Connect { transport_id: transport_id.to_owned(), dtls_parameters, reply: self.reply(request) });
    }

    fn produce(&self, request: u64, transport_id: &str, kind: &str, rtp_parameters: &str) {
        let rtp_parameters = mediasoup_rtp_parameters(serde_json::from_str(rtp_parameters).unwrap_or(Value::Null));
        (self.handler)(Signal::Produce { transport_id: transport_id.to_owned(), kind: kind.to_owned(), rtp_parameters, reply: self.reply(request) });
    }

    fn connection_state(&self, transport_id: &str, state: &str) {
        (self.handler)(Signal::ConnectionState { transport_id: transport_id.to_owned(), state: state.to_owned() });
    }
}

/// Fields of mediasoup's `RtpEncodingParameters`, plus `active`. libmediasoupclient copies
/// WebRTC-only fields such as `networkPriority` into encodings; mediasoup-client in the browser
/// doesn't send them, and the server rejects unknown fields.
const ENCODING_FIELDS: &[&str] = &["ssrc", "rid", "codecPayloadType", "rtx", "dtx", "scalabilityMode", "scaleResolutionDownBy", "maxBitrate", "active"];

fn mediasoup_rtp_parameters(mut parameters: Value) -> Value {
    if let Some(encodings) = parameters.get_mut("encodings").and_then(Value::as_array_mut) {
        for encoding in encodings.iter_mut().filter_map(Value::as_object_mut) {
            encoding.retain(|key, _| ENCODING_FIELDS.contains(&key.as_str()));
        }
    }
    parameters
}

type Command = Box<dyn FnOnce(Pin<&mut Engine>) + Send>;

/// Which audio device the engine uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioBackend {
    /// The platform's default audio layer (PulseAudio/PipeWire, ALSA, Core Audio).
    Platform,
    /// A 440 Hz tone for the microphone and a level meter for playback. For tests.
    Synthetic,
}

/// One mediasoup device on a dedicated thread. Dropping it closes every transport.
pub struct MediaEngine {
    commands: Option<mpsc::Sender<Command>>,
    responder: SharedPtr<Responder>,
    thread: Option<JoinHandle<()>>,
}

// SAFETY: `responder` is thread-safe; everything else is a channel and a thread handle.
unsafe impl Send for MediaEngine {}
unsafe impl Sync for MediaEngine {}

impl MediaEngine {
    /// Starts the engine. `signals` is called from media threads and must not block.
    pub fn start(backend: AudioBackend, signals: impl Fn(Signal) + Send + Sync + 'static) -> Result<MediaEngine> {
        let responder_slot: Arc<OnceLock<SharedPtr<Responder>>> = Arc::default();
        let callbacks = Box::new(Callbacks { handler: Arc::new(signals), responder: responder_slot.clone() });
        let (commands, queue) = mpsc::channel::<Command>();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("korero-media".into())
            .spawn(move || {
                let mut engine: UniquePtr<Engine> = match ffi::bridge::new_engine(callbacks, backend == AudioBackend::Synthetic) {
                    Ok(engine) => engine,
                    Err(error) => {
                        let _ = ready_tx.send(Err(MediaError::from(error)));
                        return;
                    }
                };
                let responder = engine.responder();
                let _ = responder_slot.set(responder.clone());
                let _ = ready_tx.send(Ok(responder));
                while let Ok(command) = queue.recv() {
                    command(engine.pin_mut());
                }
                drop(engine);
            })
            .map_err(|e| MediaError::Engine(e.to_string()))?;
        let responder = ready_rx.recv().map_err(|_| MediaError::Stopped)??;
        Ok(MediaEngine { commands: Some(commands), responder, thread: Some(thread) })
    }

    /// Runs `f` on the media thread.
    async fn call<T: Send + 'static>(&self, f: impl FnOnce(Pin<&mut Engine>) -> T + Send + 'static) -> Result<T> {
        let (reply, result) = oneshot::channel();
        let command: Command = Box::new(move |engine| {
            let _ = reply.send(f(engine));
        });
        self.commands.as_ref().ok_or(MediaError::Stopped)?.send(command).map_err(|_| MediaError::Stopped)?;
        result.await.map_err(|_| MediaError::Stopped)
    }

    /// Loads the router's RTP capabilities (`media.capabilities`) and returns this device's
    /// receive capabilities, for `media.consumer.create`. Loading again returns the same.
    pub async fn load(&self, router_rtp_capabilities: &Value) -> Result<Value> {
        let text = router_rtp_capabilities.to_string();
        let caps = self.call(move |engine| engine.load(&text)).await??;
        serde_json::from_str(&caps).map_err(|e| MediaError::Engine(e.to_string()))
    }

    pub async fn can_produce_audio(&self) -> Result<bool> {
        self.call(|engine| engine.can_produce_audio()).await
    }

    /// Creates a transport from a `media.transport.create` response, replacing any previous one
    /// in that direction.
    pub async fn create_transport(&self, direction: Direction, options: &Value) -> Result<()> {
        let text = options.to_string();
        Ok(self.call(move |engine| engine.create_transport(direction.is_send(), &text)).await??)
    }

    /// Closes the transport and everything on it. Closing it on the server is the caller's job.
    pub async fn close_transport(&self, direction: Direction) -> Result<()> {
        self.call(move |engine| engine.close_transport(direction.is_send())).await
    }

    pub async fn transport_stats(&self, direction: Direction) -> Result<Value> {
        let text = self.call(move |engine| engine.as_ref().transport_stats(direction.is_send())).await??;
        serde_json::from_str(&text).map_err(|e| MediaError::Engine(e.to_string()))
    }

    pub async fn restart_ice(&self, direction: Direction, ice_parameters: &Value) -> Result<()> {
        let text = ice_parameters.to_string();
        Ok(self.call(move |engine| engine.restart_ice(direction.is_send(), &text)).await??)
    }

    /// Opens the microphone and starts sending it. Raises [`Signal::Connect`] (the first time)
    /// and [`Signal::Produce`], and finishes once both are answered. Returns the producer ID.
    pub async fn produce_audio(&self, settings: AudioSettings, max_bitrate: u32) -> Result<String> {
        Ok(self.call(move |engine| engine.produce_audio(&settings, max_bitrate)).await??)
    }

    pub async fn set_max_bitrate(&self, max_bitrate: u32) -> Result<()> {
        Ok(self.call(move |engine| engine.set_max_bitrate(max_bitrate)).await??)
    }

    /// Lets the microphone through or sends silence, without renegotiating.
    pub async fn set_sending(&self, enabled: bool) -> Result<()> {
        self.call(move |engine| engine.set_sending(enabled)).await
    }

    /// Adds a consumer from a `media.consumer.create` response. Raises [`Signal::Connect`] the
    /// first time. `volume` is a gain: 1.0 is unchanged.
    pub async fn consume(&self, options: &Value, volume: f64) -> Result<()> {
        let text = options.to_string();
        Ok(self.call(move |engine| engine.consume(&text, volume)).await??)
    }

    pub async fn close_consumer(&self, producer_id: &str) -> Result<()> {
        let id = producer_id.to_owned();
        self.call(move |engine| engine.close_consumer(&id)).await
    }

    pub async fn set_volume(&self, producer_id: &str, volume: f64) -> Result<()> {
        let id = producer_id.to_owned();
        self.call(move |engine| engine.set_volume(&id, volume)).await
    }

    pub async fn consumer_stats(&self, producer_id: &str) -> Result<Value> {
        let id = producer_id.to_owned();
        let text = self.call(move |engine| engine.as_ref().consumer_stats(&id)).await??;
        serde_json::from_str(&text).map_err(|e| MediaError::Engine(e.to_string()))
    }

    pub async fn audio_devices(&self, input: bool) -> Result<Vec<DeviceInfo>> {
        self.call(move |engine| engine.as_ref().audio_devices(input)).await
    }

    /// Selects a native device index from [`audio_devices`](Self::audio_devices), or the default with `None`.
    pub async fn select_audio_device(&self, input: bool, index: Option<usize>) -> Result<()> {
        let index = index.map_or(-1, |i| i as i32);
        Ok(self.call(move |engine| engine.select_audio_device(input, index)).await??)
    }

    /// Sets the microphone's input level, input mode and noise gate. Applies to the next frame.
    pub async fn set_transmit_config(&self, config: TransmitConfig) -> Result<()> {
        self.call(move |engine| engine.as_ref().set_transmit_config(&config)).await
    }

    /// Presses or releases the talk key, for push-to-talk and toggle-to-talk.
    pub async fn set_talking(&self, talking: bool) -> Result<()> {
        self.call(move |engine| engine.as_ref().set_talking(talking)).await
    }

    /// Whether the microphone is open and speaking, and its raw peak since the last call.
    pub async fn take_transmit_state(&self) -> Result<TransmitState> {
        self.call(|engine| engine.as_ref().take_transmit_state()).await
    }

    /// Peak microphone and playback levels (0 to 1) since the last call.
    pub async fn take_levels(&self) -> Result<(f32, f32)> {
        self.call(|engine| (engine.as_ref().take_input_level(), engine.as_ref().take_output_level())).await
    }
}

impl Drop for MediaEngine {
    fn drop(&mut self) {
        // Free a media thread that is waiting on an answer, then let it close everything.
        if let Some(responder) = self.responder.as_ref() {
            responder.fail_all("The voice engine closed.");
        }
        self.commands.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The audio devices, without a running engine. Opens the audio layer briefly, so call it off the
/// UI thread. On Linux and macOS the first entry is the system default.
pub fn audio_devices(backend: AudioBackend, input: bool) -> Vec<DeviceInfo> {
    ffi::bridge::list_audio_devices(backend == AudioBackend::Synthetic, input)
}

impl DeviceInfo {
    /// Windows uses the Core Audio endpoint ID so devices with the same name can be selected.
    pub fn preference(&self) -> &str {
        if cfg!(windows) && !self.id.is_empty() { &self.id } else { &self.name }
    }
}

/// Resolves a saved device preference to its audio module index. Missing devices use the default.
pub fn device_index(devices: &[DeviceInfo], preference: Option<&str>) -> Option<usize> {
    let preference = preference.filter(|value| !value.is_empty())?;
    devices.iter().find(|d| d.preference() == preference)
        .or_else(|| devices.iter().find(|d| d.name == preference))
        .map(|d| usize::from(d.index))
}

/// "Listen to microphone": plays the microphone back through the input level, input mode and
/// noise gate a call would use. Opens its own audio device; dropping it closes the device.
pub struct Monitor {
    inner: UniquePtr<ffi::bridge::Monitor>,
}

impl Monitor {
    /// Starts the preview on the selected devices (`None` for the default). Blocks while the audio
    /// device opens, so call it off the UI thread.
    pub fn start(backend: AudioBackend, config: TransmitConfig, input: Option<&str>, output: Option<&str>) -> Result<Monitor> {
        let synthetic = backend == AudioBackend::Synthetic;
        let index = |is_input: bool, name: Option<&str>| match name {
            Some(_) => device_index(&ffi::bridge::list_audio_devices(synthetic, is_input), name).map_or(-1, |i| i as i32),
            None => -1,
        };
        let inner = ffi::bridge::new_monitor(synthetic, &config, index(true, input), index(false, output))?;
        Ok(Monitor { inner })
    }

    pub fn set_transmit_config(&self, config: TransmitConfig) {
        self.inner.set_transmit_config(&config);
    }

    pub fn set_talking(&self, talking: bool) {
        self.inner.set_talking(talking);
    }

    pub fn take_transmit_state(&self) -> TransmitState {
        self.inner.take_transmit_state()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_webrtc_only_encoding_fields() {
        let parameters = serde_json::json!({ "mid": "0", "encodings": [{ "ssrc": 1, "dtx": false, "maxBitrate": 64000, "networkPriority": 1, "active": true }] });
        let cleaned = mediasoup_rtp_parameters(parameters);
        assert_eq!(cleaned["encodings"][0], serde_json::json!({ "ssrc": 1, "dtx": false, "maxBitrate": 64000, "active": true }));
        assert_eq!(cleaned["mid"], "0");
    }

    #[test]
    fn starts_lists_devices_and_stops() {
        let engine = MediaEngine::start(AudioBackend::Synthetic, |_| {}).unwrap();
        let inputs = futures::executor::block_on(engine.audio_devices(true)).unwrap();
        assert_eq!(inputs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Synthetic tone"]);
        assert!(!futures::executor::block_on(engine.can_produce_audio()).unwrap(), "nothing is loaded yet");
        let error = futures::executor::block_on(engine.produce_audio(AudioSettings::default(), 64_000)).unwrap_err();
        assert_eq!(error, MediaError::Engine("No send transport.".into()));
        drop(engine);
    }

    #[test]
    fn lists_devices_without_an_engine() {
        let inputs = audio_devices(AudioBackend::Synthetic, true);
        assert_eq!(inputs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Synthetic tone"]);
        assert_eq!(device_index(&inputs, Some("Synthetic tone")), Some(0));
        assert_eq!(device_index(&inputs, Some("Gone")), None);
    }

    #[test]
    fn resolves_device_preferences_to_native_indexes() {
        let devices = [
            DeviceInfo { name: "Headset".into(), id: "first".into(), index: 2 },
            DeviceInfo { name: "Headset".into(), id: "second".into(), index: 5 },
        ];
        assert_eq!(device_index(&devices, Some("Headset")), Some(2));
        assert_eq!(device_index(&devices, None), None);
        assert_eq!(device_index(&devices, Some("unplugged")), None);
        #[cfg(windows)]
        assert_eq!(device_index(&devices, Some(devices[1].preference())), Some(5));
    }

    /// Waits for the monitor's gate, polling its state.
    fn watch(monitor: &Monitor, millis: u64) -> TransmitState {
        let mut seen = TransmitState::default();
        for _ in 0..millis / 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let state = monitor.take_transmit_state();
            seen.level = seen.level.max(state.level);
            seen.speaking = state.speaking;
            seen.open = state.open;
        }
        seen
    }

    #[test]
    fn monitor_follows_the_input_mode() {
        // The synthetic microphone is a steady 440 Hz tone with a peak of 0.3.
        let monitor = Monitor::start(AudioBackend::Synthetic, TransmitConfig::open(), None, None).unwrap();
        let state = watch(&monitor, 300);
        assert!((state.level - 0.3).abs() < 0.02, "{state:?}");
        assert!(state.open && state.speaking, "{state:?}");

        // Push-to-talk stays closed until the key is held.
        monitor.set_transmit_config(TransmitConfig { mode: TransmitMode::PushToTalk, ..TransmitConfig::default() });
        let state = watch(&monitor, 400);
        assert!(!state.open && !state.speaking, "{state:?}");
        assert!(state.level > 0.2, "the meter shows the raw microphone: {state:?}");
        monitor.set_talking(true);
        let state = watch(&monitor, 300);
        assert!(state.open && state.speaking, "{state:?}");
        monitor.set_talking(false);

        // Voice activity opens above its threshold and stays shut below it.
        let activity = |threshold: f32| TransmitConfig { mode: TransmitMode::Activity, activity_threshold: threshold, activity_hold_ms: 0, ..TransmitConfig::default() };
        monitor.set_transmit_config(activity(0.2));
        assert!(watch(&monitor, 300).open);
        monitor.set_transmit_config(activity(0.5));
        let state = watch(&monitor, 400);
        assert!(!state.open && !state.speaking, "{state:?}");

        // The input level scales the signal before the threshold: 0.3 at 50% is under 0.2.
        monitor.set_transmit_config(TransmitConfig { input_level: 0.5, ..activity(0.2) });
        assert!(!watch(&monitor, 400).open);

        // Automatic mode opens for sound well above the background. The tone is too loud to count
        // as background, so it stays open.
        monitor.set_transmit_config(TransmitConfig::default());
        let state = watch(&monitor, 600);
        assert!(state.open && state.speaking, "{state:?}");
        drop(monitor);
    }
}
