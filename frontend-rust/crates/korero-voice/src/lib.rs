//! Voice for one server session: the Rust port of `frontend/src/lib/media/web-voice.ts`.
//!
//! [`Voice`] follows the session. Feed it every [`SessionView`] and server [`Event`]. While the
//! session's snapshot puts this connection in a channel, it opens a [`Room`]: a media engine with
//! a send side (microphone) and a receive side (everyone else), each torn down and rebuilt when
//! its permission changes, as the web client does:
//!
//! - receive while `!deafened && !adminDeafened && !afk`;
//! - send while also `!muted && !adminMuted && canTalk != false`.
//!
//! A room belongs to one socket generation and one channel. A reconnect or a channel change
//! closes it and opens a new one, since the server forgets media with the socket. `media.reset`
//! rebuilds the room; `media.transportFailed`, or a transport whose connection fails, rebuilds
//! that direction, up to [`MAX_RETRIES`] times in a row.
//!
//! Everything runs on one tokio task. Media calls run on the engine's own thread, and the
//! engine's connect and produce callbacks are answered by separate tasks, so nothing blocks.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::oneshot;
use korero_client::{Event, Phase, SessionHandle, SessionView, Snapshot};
pub use korero_media::{audio_devices, AudioBackend, AudioSettings, DeviceInfo, Monitor, TransmitConfig, TransmitMode, TransmitState};
use korero_media::{device_index, Direction, MediaEngine, Signal};
use serde_json::{json, Value};
use tokio::sync::mpsc;

/// Consecutive rebuilds of a failing direction before it reports an error and stops.
pub const MAX_RETRIES: u32 = 3;
/// How often "transmitting" is read from the engine. The engine holds it for 300 ms itself.
const LEVEL_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceSettings {
    pub backend: AudioBackend,
    pub audio: AudioSettings,
    /// Device preferences from [`Voice::devices`]. A missing device uses the system default.
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    /// Input level, input mode and noise gate.
    pub transmit: TransmitConfig,
    /// Gain for all playback, on top of each person's volume; 1.0 is unchanged.
    pub output_level: f64,
    /// Per-account playback gain; 1.0 is unchanged.
    pub volumes: HashMap<String, f64>,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings {
            backend: AudioBackend::Platform,
            audio: AudioSettings::default(),
            input_device: None,
            output_device: None,
            transmit: TransmitConfig::default(),
            output_level: 1.0,
            volumes: HashMap::new(),
        }
    }
}

/// Mirrors the web client's `VoiceState["voice"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceMode {
    /// In a channel but not sending yet (connecting).
    Idle,
    Active,
    Muted,
    Deafened,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceStatus {
    /// The channel whose audio this is, or `None` when not in voice.
    pub channel_id: Option<String>,
    pub mode: VoiceMode,
    pub error: Option<String>,
    /// The microphone is being sent and the input mode lets speech through.
    pub transmitting: bool,
}

impl VoiceStatus {
    fn off() -> Self {
        VoiceStatus { channel_id: None, mode: VoiceMode::Idle, error: None, transmitting: false }
    }
}

enum Command {
    View(SessionView),
    Event(u64, Event),
    TransportState { room: u64, transport_id: String, state: String },
    Configure(VoiceSettings),
    SetVolume(String, f64),
    SetTalking(bool),
    Devices(bool, oneshot::Sender<Vec<DeviceInfo>>),
    Levels(oneshot::Sender<(f32, f32)>),
    Close(oneshot::Sender<()>),
}

/// The voice of one session. Dropping it closes the room without waiting.
pub struct Voice {
    commands: mpsc::UnboundedSender<Command>,
}

impl Voice {
    /// Starts the voice task on the current tokio runtime. `status` is called on that task
    /// whenever the status changes.
    pub fn start(session: SessionHandle, settings: VoiceSettings, status: impl Fn(VoiceStatus) + Send + Sync + 'static) -> Voice {
        let (commands, queue) = mpsc::unbounded_channel();
        let actor = Actor {
            session,
            settings,
            report: Box::new(status),
            commands: commands.downgrade(),
            room: None,
            rooms: 0,
            snapshot: None,
            talking: false,
            speaking: false,
            status: VoiceStatus::off(),
        };
        tokio::spawn(actor.run(queue));
        Voice { commands }
    }

    pub fn view(&self, view: &SessionView) {
        let _ = self.commands.send(Command::View(view.clone()));
    }

    /// A server event from socket `generation`. Only `media.*` events matter.
    pub fn event(&self, generation: u64, event: &Event) {
        if event.kind.starts_with("media.") {
            let _ = self.commands.send(Command::Event(generation, event.clone()));
        }
    }

    /// Applies new settings. Audio processing or device changes rebuild the send side.
    pub fn configure(&self, settings: VoiceSettings) {
        let _ = self.commands.send(Command::Configure(settings));
    }

    pub fn set_volume(&self, account_id: &str, gain: f64) {
        let _ = self.commands.send(Command::SetVolume(account_id.to_owned(), gain));
    }

    /// Presses or releases the talk key, for push-to-talk and toggle-to-talk.
    pub fn set_talking(&self, talking: bool) {
        let _ = self.commands.send(Command::SetTalking(talking));
    }

    /// Audio devices of the open room's engine, or none when not in voice.
    pub async fn devices(&self, input: bool) -> Vec<DeviceInfo> {
        let (reply, result) = oneshot::channel();
        let _ = self.commands.send(Command::Devices(input, reply));
        result.await.unwrap_or_default()
    }

    /// Peak microphone and playback levels since the last call, for tests and meters.
    pub async fn levels(&self) -> (f32, f32) {
        let (reply, result) = oneshot::channel();
        let _ = self.commands.send(Command::Levels(reply));
        result.await.unwrap_or_default()
    }

    /// Leaves voice cleanly: closes the transports on the server and stops the engine.
    pub async fn close(self) {
        let (reply, done) = oneshot::channel();
        if self.commands.send(Command::Close(reply)).is_ok() {
            let _ = done.await;
        }
    }
}

#[derive(Default)]
struct SendSide {
    transport_id: Option<String>,
    producing: bool,
}

#[derive(Default)]
struct ReceiveSide {
    transport_id: Option<String>,
    /// Producer ID to (consumer ID, account ID).
    consumers: HashMap<String, (String, String)>,
}

/// Media for one channel on one socket.
struct Room {
    id: u64,
    generation: u64,
    channel_id: String,
    connection_id: String,
    engine: Arc<MediaEngine>,
    receive_capabilities: Option<Value>,
    can_send: bool,
    can_receive: bool,
    bitrate: u32,
    send: SendSide,
    receive: ReceiveSide,
    send_error: Option<String>,
    receive_error: Option<String>,
    send_failures: u32,
    receive_failures: u32,
}

struct Actor {
    session: SessionHandle,
    settings: VoiceSettings,
    report: Box<dyn Fn(VoiceStatus) + Send + Sync>,
    commands: mpsc::WeakUnboundedSender<Command>,
    room: Option<Room>,
    rooms: u64,
    snapshot: Option<(u64, Arc<Snapshot>)>,
    /// The talk key is held.
    talking: bool,
    /// The engine reports speech getting through the input mode.
    speaking: bool,
    status: VoiceStatus,
}

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Actor {
    async fn run(mut self, mut queue: mpsc::UnboundedReceiver<Command>) {
        let mut levels = tokio::time::interval(LEVEL_INTERVAL);
        levels.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                command = queue.recv() => match command {
                    Some(Command::Close(done)) => {
                        self.close_room().await;
                        self.publish();
                        let _ = done.send(());
                        return;
                    }
                    Some(command) => self.handle(command).await,
                    None => {
                        self.close_room().await;
                        return;
                    }
                },
                _ = levels.tick(), if self.room.as_ref().is_some_and(|r| r.send.producing) => self.measure().await,
            }
            self.publish();
        }
    }

    async fn handle(&mut self, command: Command) {
        match command {
            Command::View(view) => self.view(view).await,
            Command::Event(generation, event) => self.event(generation, event).await,
            Command::TransportState { room, transport_id, state } => {
                if state == "failed" && self.room.as_ref().is_some_and(|r| r.id == room) {
                    self.transport_failed(&transport_id).await;
                }
            }
            Command::Configure(settings) => {
                let previous = std::mem::replace(&mut self.settings, settings);
                if previous.volumes != self.settings.volumes || previous.output_level != self.settings.output_level {
                    self.apply_volumes().await;
                }
                if previous.transmit != self.settings.transmit {
                    if let Some(room) = &self.room {
                        let _ = room.engine.set_transmit_config(self.settings.transmit).await;
                    }
                }
                if previous.backend != self.settings.backend {
                    self.rebuild_room().await;
                } else if previous.audio != self.settings.audio || previous.input_device != self.settings.input_device || previous.output_device != self.settings.output_device {
                    if let Some(room) = &self.room {
                        select_devices(&room.engine, &self.settings).await;
                    }
                    self.restart_sending().await;
                }
            }
            Command::SetVolume(account, gain) => {
                self.settings.volumes.insert(account, gain);
                self.apply_volumes().await;
            }
            Command::SetTalking(talking) => {
                self.talking = talking;
                if let Some(room) = &self.room {
                    let _ = room.engine.set_talking(talking).await;
                }
            }
            Command::Devices(input, reply) => {
                let devices = match &self.room {
                    Some(room) => room.engine.audio_devices(input).await.unwrap_or_default(),
                    None => Vec::new(),
                };
                let _ = reply.send(devices);
            }
            Command::Levels(reply) => {
                let levels = match &self.room {
                    Some(room) => room.engine.take_levels().await.unwrap_or_default(),
                    None => (0.0, 0.0),
                };
                let _ = reply.send(levels);
            }
            Command::Close(_) => unreachable!(),
        }
    }

    // Room lifecycle -----------------------------------------------------------------------

    async fn view(&mut self, view: SessionView) {
        let target = match (&view.phase, &view.snapshot) {
            (Phase::Online, Some(snapshot)) => snapshot.channel_id.clone().map(|channel| (view.generation, channel, snapshot.clone())),
            _ => None,
        };
        let Some((generation, channel_id, snapshot)) = target else {
            self.snapshot = None;
            self.close_room().await;
            return;
        };
        if self.room.as_ref().is_some_and(|r| r.generation != generation || r.channel_id != channel_id) {
            self.close_room().await;
        }
        self.snapshot = Some((generation, snapshot.clone()));
        if self.room.is_none() {
            if let Err(error) = self.open_room(generation, &channel_id, &snapshot.connection_id).await {
                self.status = VoiceStatus { channel_id: Some(channel_id), mode: VoiceMode::Error, error: Some(error), transmitting: false };
                return;
            }
        }
        self.update(&snapshot).await;
    }

    async fn open_room(&mut self, generation: u64, channel_id: &str, connection_id: &str) -> Result<(), String> {
        self.rooms += 1;
        let id = self.rooms;
        let signals = signal_handler(self.session.clone(), generation, id, self.commands.clone());
        let backend = self.settings.backend;
        let engine = tokio::task::spawn_blocking(move || MediaEngine::start(backend, signals)).await.map_err(error_text)?.map_err(error_text)?;
        let engine = Arc::new(engine);
        select_devices(&engine, &self.settings).await;
        let _ = engine.set_transmit_config(self.settings.transmit).await;
        let _ = engine.set_talking(self.talking).await;
        self.room = Some(Room {
            id,
            generation,
            channel_id: channel_id.to_owned(),
            connection_id: connection_id.to_owned(),
            engine,
            receive_capabilities: None,
            can_send: false,
            can_receive: false,
            bitrate: 0,
            send: SendSide::default(),
            receive: ReceiveSide::default(),
            send_error: None,
            receive_error: None,
            send_failures: 0,
            receive_failures: 0,
        });
        Ok(())
    }

    async fn close_room(&mut self) {
        let Some(room) = self.room.take() else { return };
        // Transports first, so the server releases them now rather than when the socket goes.
        for (direction, transport) in [(Direction::Send, room.send.transport_id.clone()), (Direction::Receive, room.receive.transport_id.clone())] {
            let _ = room.engine.close_transport(direction).await;
            if let Some(transport_id) = transport {
                let _ = self.session.request_on(room.generation, "media.transport.close", json!({ "transportId": transport_id })).await;
            }
        }
        let engine = room.engine;
        // Stopping the engine joins its thread.
        let _ = tokio::task::spawn_blocking(move || drop(engine)).await;
        self.speaking = false;
    }

    /// Replaces the room with a fresh engine, keeping the channel.
    async fn rebuild_room(&mut self) {
        self.close_room().await;
        if let Some((generation, snapshot)) = self.snapshot.clone() {
            if let Some(channel_id) = snapshot.channel_id.clone() {
                if let Err(error) = self.open_room(generation, &channel_id, &snapshot.connection_id).await {
                    self.status = VoiceStatus { channel_id: Some(channel_id), mode: VoiceMode::Error, error: Some(error), transmitting: false };
                    return;
                }
                self.update(&snapshot).await;
            }
        }
    }

    /// Applies the member's permissions and the channel bitrate.
    async fn update(&mut self, snapshot: &Snapshot) {
        let Some(room) = self.room.as_mut() else { return };
        let Some(me) = snapshot.me() else { return };
        let (receive, send, bitrate) = (me.can_receive(), me.can_send(), snapshot.audio_bitrate());
        let bitrate_changed = bitrate != room.bitrate;
        room.bitrate = bitrate;
        if receive != room.can_receive {
            room.can_receive = receive;
            room.receive_failures = 0;
            self.restart_receiving().await;
        }
        let room = self.room.as_mut().unwrap();
        if send != room.can_send {
            room.can_send = send;
            room.send_failures = 0;
            self.restart_sending().await;
        } else if send && bitrate_changed && room.send.producing {
            if let Err(error) = room.engine.set_max_bitrate(bitrate).await {
                room.send_error = Some(error.to_string());
            }
        }
    }

    // Media events ---------------------------------------------------------------------------

    async fn event(&mut self, generation: u64, event: Event) {
        let Some(room) = self.room.as_ref() else { return };
        if room.generation != generation {
            return;
        }
        let payload = &event.payload;
        let text = |key: &str| payload.get(key).and_then(Value::as_str).map(str::to_owned);
        if text("channelId").is_some_and(|channel| channel != room.channel_id) {
            return;
        }
        match event.kind.as_str() {
            "media.reset" => self.rebuild_room().await,
            "media.transportFailed" => {
                if let Some(transport_id) = text("transportId") {
                    self.transport_failed(&transport_id).await;
                }
            }
            "media.producerAvailable" => {
                let (Some(producer_id), Some(connection_id)) = (text("producerId"), text("connectionId")) else { return };
                if connection_id != room.connection_id && room.can_receive && room.receive.transport_id.is_some() {
                    self.subscribe(&producer_id).await;
                }
            }
            "media.producerClosed" | "media.consumerClosed" => {
                if let Some(producer_id) = text("producerId") {
                    self.unsubscribe(&producer_id).await;
                }
            }
            _ => {}
        }
    }

    async fn transport_failed(&mut self, transport_id: &str) {
        let Some(room) = self.room.as_mut() else { return };
        if room.send.transport_id.as_deref() == Some(transport_id) {
            room.send_failures += 1;
            if room.send_failures > MAX_RETRIES {
                room.send_error = Some("Voice connection failed.".into());
                self.stop_sending().await;
            } else {
                self.restart_sending().await;
            }
        } else if room.receive.transport_id.as_deref() == Some(transport_id) {
            room.receive_failures += 1;
            if room.receive_failures > MAX_RETRIES {
                room.receive_error = Some("Voice connection failed.".into());
                self.stop_receiving().await;
            } else {
                self.restart_receiving().await;
            }
        }
    }

    // Sending --------------------------------------------------------------------------------

    async fn load(&mut self) -> Result<Value, String> {
        let room = self.room.as_mut().ok_or("Not in voice.")?;
        if let Some(capabilities) = &room.receive_capabilities {
            return Ok(capabilities.clone());
        }
        let router = self.session.request_on(room.generation, "media.capabilities", json!({})).await.map_err(error_text)?;
        let capabilities = room.engine.load(&router).await.map_err(error_text)?;
        room.receive_capabilities = Some(capabilities.clone());
        Ok(capabilities)
    }

    async fn stop_sending(&mut self) {
        let Some(room) = self.room.as_mut() else { return };
        let transport = room.send.transport_id.take();
        room.send.producing = false;
        let _ = room.engine.close_transport(Direction::Send).await;
        if let Some(transport_id) = transport {
            let _ = self.session.request_on(room.generation, "media.transport.close", json!({ "transportId": transport_id })).await;
        }
        self.speaking = false;
    }

    async fn restart_sending(&mut self) {
        self.stop_sending().await;
        let Some(room) = self.room.as_mut() else { return };
        room.send_error = None;
        if !room.can_send {
            return;
        }
        if let Err(error) = self.start_sending().await {
            log::warn!("voice: sending failed: {error}");
            if let Some(room) = self.room.as_mut() {
                room.send_error = Some(error);
            }
            self.stop_sending().await;
        }
    }

    async fn start_sending(&mut self) -> Result<(), String> {
        self.load().await?;
        let room = self.room.as_mut().ok_or("Not in voice.")?;
        if !room.engine.can_produce_audio().await.map_err(error_text)? {
            return Err("This server's audio codecs aren't supported.".into());
        }
        let options = self.session.request_on(room.generation, "media.transport.create", json!({ "direction": "send" })).await.map_err(error_text)?;
        room.send.transport_id = options["id"].as_str().map(str::to_owned);
        room.engine.create_transport(Direction::Send, &options).await.map_err(error_text)?;
        room.engine.produce_audio(self.settings.audio, room.bitrate).await.map_err(error_text)?;
        room.send.producing = true;
        Ok(())
    }

    // Receiving ------------------------------------------------------------------------------

    async fn stop_receiving(&mut self) {
        let Some(room) = self.room.as_mut() else { return };
        room.receive.consumers.clear();
        let transport = room.receive.transport_id.take();
        let _ = room.engine.close_transport(Direction::Receive).await;
        if let Some(transport_id) = transport {
            let _ = self.session.request_on(room.generation, "media.transport.close", json!({ "transportId": transport_id })).await;
        }
    }

    async fn restart_receiving(&mut self) {
        self.stop_receiving().await;
        let Some(room) = self.room.as_mut() else { return };
        room.receive_error = None;
        if !room.can_receive {
            return;
        }
        if let Err(error) = self.start_receiving().await {
            log::warn!("voice: receiving failed: {error}");
            if let Some(room) = self.room.as_mut() {
                room.receive_error = Some(error);
            }
            self.stop_receiving().await;
        }
    }

    async fn start_receiving(&mut self) -> Result<(), String> {
        self.load().await?;
        let room = self.room.as_mut().ok_or("Not in voice.")?;
        let options = self.session.request_on(room.generation, "media.transport.create", json!({ "direction": "receive" })).await.map_err(error_text)?;
        room.receive.transport_id = options["id"].as_str().map(str::to_owned);
        room.engine.create_transport(Direction::Receive, &options).await.map_err(error_text)?;
        let producers = self.session.request_on(room.generation, "media.producers", json!({})).await.map_err(error_text)?;
        let own = room.connection_id.clone();
        let sources: Vec<String> = producers
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["connectionId"].as_str() != Some(own.as_str()))
            .filter_map(|p| p["producerId"].as_str().map(str::to_owned))
            .collect();
        for producer_id in sources {
            self.subscribe(&producer_id).await;
        }
        Ok(())
    }

    /// Consumes one producer. Failures are expected (the publisher may have just left) and only
    /// logged.
    async fn subscribe(&mut self, producer_id: &str) {
        let Some(room) = self.room.as_mut() else { return };
        let (Some(transport_id), Some(capabilities)) = (room.receive.transport_id.clone(), room.receive_capabilities.clone()) else { return };
        if room.receive.consumers.contains_key(producer_id) {
            return;
        }
        let request = json!({ "transportId": transport_id, "producerId": producer_id, "rtpCapabilities": capabilities });
        let options = match self.session.request_on(room.generation, "media.consumer.create", request).await {
            Ok(options) => options,
            Err(error) => {
                log::debug!("voice: couldn't consume {producer_id}: {error}");
                return;
            }
        };
        let consumer_id = options["id"].as_str().unwrap_or_default().to_owned();
        let account_id = options["accountId"].as_str().unwrap_or_default().to_owned();
        let gain = self.settings.volumes.get(&account_id).copied().unwrap_or(1.0) * self.settings.output_level;
        let mut result = room.engine.consume(&options, gain).await.map_err(error_text).map(|_| Value::Null);
        if result.is_ok() {
            result = self.session.request_on(room.generation, "media.consumer.resume", json!({ "consumerId": consumer_id })).await.map_err(error_text);
        }
        match result {
            Ok(_) => {
                room.receive.consumers.insert(producer_id.to_owned(), (consumer_id, account_id));
            }
            Err(error) => {
                log::debug!("voice: couldn't play {producer_id}: {error}");
                let _ = room.engine.close_consumer(producer_id).await;
                let _ = self.session.request_on(room.generation, "media.consumer.close", json!({ "consumerId": consumer_id })).await;
            }
        }
    }

    async fn unsubscribe(&mut self, producer_id: &str) {
        let Some(room) = self.room.as_mut() else { return };
        if room.receive.consumers.remove(producer_id).is_some() {
            let _ = room.engine.close_consumer(producer_id).await;
        }
    }

    /// Playback gain for one person: their volume times the output level.
    fn gain(&self, account_id: &str) -> f64 {
        self.settings.volumes.get(account_id).copied().unwrap_or(1.0) * self.settings.output_level
    }

    async fn apply_volumes(&mut self) {
        let Some(room) = self.room.as_ref() else { return };
        for (producer_id, (_, account)) in &room.receive.consumers {
            let _ = room.engine.set_volume(producer_id, self.gain(account)).await;
        }
    }

    // Status ---------------------------------------------------------------------------------

    async fn measure(&mut self) {
        let Some(room) = self.room.as_ref() else { return };
        if let Ok(state) = room.engine.take_transmit_state().await {
            self.speaking = state.speaking;
        }
    }

    fn publish(&mut self) {
        let status = match &self.room {
            None if self.status.mode == VoiceMode::Error && self.snapshot.is_some() => self.status.clone(),
            None => VoiceStatus::off(),
            Some(room) => {
                let error = room.send_error.clone().or_else(|| room.receive_error.clone());
                let mode = if error.is_some() {
                    VoiceMode::Error
                } else if !room.can_receive {
                    VoiceMode::Deafened
                } else if !room.can_send {
                    VoiceMode::Muted
                } else if room.send.producing {
                    VoiceMode::Active
                } else {
                    VoiceMode::Idle
                };
                let transmitting = room.send.producing && self.speaking;
                VoiceStatus { channel_id: Some(room.channel_id.clone()), mode, error, transmitting }
            }
        };
        if status != self.status {
            self.status = status.clone();
            (self.report)(status);
        }
    }
}

/// Picks the configured devices. A device that has gone away falls back to the default.
async fn select_devices(engine: &MediaEngine, settings: &VoiceSettings) {
    for (input, preference) in [(true, &settings.input_device), (false, &settings.output_device)] {
        let index = match preference.as_deref() {
            Some(preference) => device_index(&engine.audio_devices(input).await.unwrap_or_default(), Some(preference)),
            None => None,
        };
        if let Err(error) = engine.select_audio_device(input, index).await {
            log::warn!("voice: couldn't select the audio device: {error}");
        }
    }
}

/// Answers the engine's signals over the socket the room belongs to.
fn signal_handler(session: SessionHandle, generation: u64, room: u64, commands: mpsc::WeakUnboundedSender<Command>) -> impl Fn(Signal) + Send + Sync + 'static {
    let runtime = tokio::runtime::Handle::current();
    move |signal| match signal {
        Signal::Connect { transport_id, dtls_parameters, reply } => {
            let session = session.clone();
            runtime.spawn(async move {
                let result = session.request_on(generation, "media.transport.connect", json!({ "transportId": transport_id, "dtlsParameters": dtls_parameters })).await;
                reply.send(result.map(|_| ()).map_err(error_text));
            });
        }
        Signal::Produce { transport_id, kind, rtp_parameters, reply } => {
            let session = session.clone();
            runtime.spawn(async move {
                let result = session.request_on(generation, "media.producer.create", json!({ "transportId": transport_id, "kind": kind, "rtpParameters": rtp_parameters })).await;
                reply.send(result.map_err(error_text).and_then(|value| value["id"].as_str().map(str::to_owned).ok_or_else(|| "The server returned no producer ID.".to_owned())));
            });
        }
        Signal::ConnectionState { transport_id, state } => {
            if let Some(commands) = commands.upgrade() {
                let _ = commands.send(Command::TransportState { room, transport_id, state });
            }
        }
    }
}
