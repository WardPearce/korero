//! A signed-in session with one server, modelled on `ServerSession` in `frontend/electron/session.mjs`.
//!
//! One tokio task owns the connection lifecycle. It fetches a ticket, opens the socket,
//! authenticates, restores presence and the joined channel, sends heartbeats, renews the ticket
//! after a token refresh, and reconnects with exponential backoff and jitter. Each socket has a
//! new *generation*: results from an older generation are dropped, and media must be rebuilt.
//!
//! Callers talk to it through a cloneable [`SessionHandle`] and receive [`SessionEvent`]s on the
//! channel given to [`Session::start`]. The channel is runtime-agnostic, so a GPUI task can poll it.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::channel::{mpsc as fmpsc, oneshot};
use futures::StreamExt;
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

use crate::error::{Error, ErrorCode, Result};
use crate::http::ServerHttp;
use crate::protocol::{Credentials, Event, PresenceUpdate, Snapshot, PROTOCOL_VERSION, SNAPSHOT_EVENTS};
use crate::socket::{Wire, WireEvent};

/// Refresh the access token when it has less than this long left.
const REFRESH_MARGIN_MS: i64 = 15_000;
/// How often the connected loop checks the token and heartbeat deadlines.
const TICK: Duration = Duration::from_secs(10);
const MAX_BACKOFF_EXPONENT: u32 = 4;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    Online,
    /// Waiting to try again after a dropped connection; `error` says why.
    Reconnecting,
    /// Stopped. Reconnecting needs the user: signing in again, approving a new certificate, or
    /// waiting out a kick.
    Failed,
    Closed,
}

/// Everything a UI needs to draw the connection. Cheap to clone.
#[derive(Clone, Debug)]
pub struct SessionView {
    pub phase: Phase,
    pub generation: u64,
    pub snapshot: Option<Arc<Snapshot>>,
    pub error: Option<String>,
    /// Why the session failed, when it did, so the UI can offer the right recovery.
    pub failure: Option<Failure>,
    pub attempt: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The device session expired or was revoked: sign in again.
    SignInRequired,
    /// Kicked (close code 4403); the server refuses new connections for 60 seconds.
    Kicked,
    /// The certificate or server identity no longer matches the approved one.
    TrustChanged,
    ServerOutdated,
}

#[derive(Debug)]
pub enum SessionEvent {
    View(SessionView),
    /// A server event, tagged with the socket generation it arrived on.
    Event { generation: u64, connection_id: String, event: Event },
    /// Refresh rotated the device credentials. Persist them; the old refresh token is spent.
    Credentials(Credentials),
}

enum Command {
    Request {
        kind: String,
        payload: Value,
        generation: Option<u64>,
        channel: Option<String>,
        reply: oneshot::Sender<Result<Value>>,
    },
    Join { channel_id: String, password: Option<String>, reply: oneshot::Sender<Result<Arc<Snapshot>>> },
    Leave { reply: oneshot::Sender<Result<Arc<Snapshot>>> },
    Presence { update: PresenceUpdate, reply: oneshot::Sender<Result<()>> },
    Reconnect,
    Close { reply: oneshot::Sender<()> },
}

/// Results of work the connected loop handed to spawned tasks.
enum Internal {
    Snapshot { generation: u64, request_id: u64, snapshot: Snapshot },
    SnapshotFailed { generation: u64 },
    Joined { generation: u64, channel_id: String, password: Option<String> },
    Left { generation: u64 },
    Presence { generation: u64, update: PresenceUpdate },
}

/// Device credentials with per-device refresh serialization (`docs/authentication.md`).
#[derive(Clone)]
pub struct Tokens {
    http: ServerHttp,
    state: Arc<AsyncMutex<Credentials>>,
    events: fmpsc::UnboundedSender<SessionEvent>,
}

impl Tokens {
    /// A valid access token, refreshing first when it is about to expire. The lock serializes
    /// refreshes, so the spent refresh token is never sent twice.
    pub async fn access_token(&self) -> Result<String> {
        let mut credentials = self.state.lock().await;
        if credentials.refresh_expires_at <= now_ms() {
            return Err(Error::Server { code: ErrorCode::AuthFailed, message: "Device session expired. Sign in again.".into(), status: None });
        }
        if credentials.access_expires_at > now_ms() + REFRESH_MARGIN_MS {
            return Ok(credentials.access_token.clone());
        }
        let next = match self.http.refresh(&credentials.refresh_token).await {
            // Another request already rotated this generation; a prompt retry of the same token
            // returns the same successor pair within the retry window.
            Err(error) if error.is_code(ErrorCode::RefreshRetry) => {
                tokio::time::sleep(Duration::from_millis(250)).await;
                self.http.refresh(&credentials.refresh_token).await?
            }
            other => other?,
        };
        if next.session_id != credentials.session_id {
            return Err(Error::Protocol("The refreshed device session changed.".into()));
        }
        *credentials = next.clone();
        let _ = self.events.unbounded_send(SessionEvent::Credentials(next));
        Ok(credentials.access_token.clone())
    }

    pub async fn credentials(&self) -> Credentials {
        self.state.lock().await.clone()
    }
}

/// A cloneable reference to a running session.
#[derive(Clone)]
pub struct SessionHandle {
    commands: fmpsc::UnboundedSender<Command>,
    tokens: Tokens,
}

impl SessionHandle {
    pub fn http(&self) -> &ServerHttp {
        &self.tokens.http
    }

    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    async fn call<T>(&self, make: impl FnOnce(oneshot::Sender<Result<T>>) -> Command) -> Result<T> {
        let (reply, response) = oneshot::channel();
        self.commands.unbounded_send(make(reply)).map_err(|_| Error::NotConnected)?;
        response.await.map_err(|_| Error::NotConnected)?
    }

    /// Sends any request on the current socket.
    pub async fn request(&self, kind: &str, payload: Value) -> Result<Value> {
        let kind = kind.to_owned();
        self.call(|reply| Command::Request { kind, payload, generation: None, channel: None, reply }).await
    }

    /// Sends a request only if the socket is still the given generation. Media signalling uses
    /// this so a request meant for an old connection never reaches a new one.
    pub async fn request_on(&self, generation: u64, kind: &str, payload: Value) -> Result<Value> {
        let kind = kind.to_owned();
        self.call(|reply| Command::Request { kind, payload, generation: Some(generation), channel: None, reply }).await
    }

    /// Sends media signalling only while the connection is still in the expected channel.
    pub async fn request_in_channel(&self, generation: u64, channel: &str, kind: &str, payload: Value) -> Result<Value> {
        let (kind, channel) = (kind.to_owned(), Some(channel.to_owned()));
        self.call(|reply| Command::Request { kind, payload, generation: Some(generation), channel, reply }).await
    }

    pub async fn join(&self, channel_id: &str, password: Option<String>) -> Result<Arc<Snapshot>> {
        let channel_id = channel_id.to_owned();
        self.call(|reply| Command::Join { channel_id, password, reply }).await
    }

    pub async fn leave(&self) -> Result<Arc<Snapshot>> {
        self.call(|reply| Command::Leave { reply }).await
    }

    /// Sets mute, deafen and AFK. The values are restored after a reconnect.
    pub async fn set_presence(&self, update: PresenceUpdate) -> Result<()> {
        self.call(|reply| Command::Presence { update, reply }).await
    }

    /// Asks a moderator for permission to talk in a channel that needs talk power. An empty
    /// message is left out.
    pub async fn request_talk(&self, message: Option<&str>) -> Result<()> {
        let payload = match message.map(str::trim).filter(|message| !message.is_empty()) {
            Some(message) => json!({ "message": message }),
            None => json!({}),
        };
        self.request("talk.request", payload).await.map(drop)
    }

    /// Withdraws this connection's pending talk request.
    pub async fn cancel_talk_request(&self) -> Result<()> {
        self.request("talk.cancelRequest", json!({})).await.map(drop)
    }

    /// Retries immediately, for a session that failed or is waiting to reconnect.
    pub fn reconnect(&self) {
        let _ = self.commands.unbounded_send(Command::Reconnect);
    }

    /// Closes the socket and stops reconnecting. Credentials stay valid.
    pub async fn close(&self) {
        let (reply, done) = oneshot::channel();
        if self.commands.unbounded_send(Command::Close { reply }).is_ok() {
            let _ = done.await;
        }
    }

    /// Revokes this device session on the server, then closes.
    pub async fn logout(&self) -> Result<()> {
        let token = self.tokens.access_token().await;
        self.close().await;
        self.tokens.http.logout(&token?).await
    }
}

pub struct Session;

impl Session {
    /// Starts connecting on the current tokio runtime.
    pub fn start(http: ServerHttp, credentials: Credentials, events: fmpsc::UnboundedSender<SessionEvent>) -> SessionHandle {
        let (commands, receiver) = fmpsc::unbounded();
        let tokens = Tokens { http: http.clone(), state: Arc::new(AsyncMutex::new(credentials)), events: events.clone() };
        let (internal, internal_rx) = fmpsc::unbounded();
        let actor = Actor {
            http,
            tokens: tokens.clone(),
            events,
            commands: receiver,
            internal,
            internal_rx,
            view: SessionView { phase: Phase::Connecting, generation: 0, snapshot: None, error: None, failure: None, attempt: 0 },
            room: None,
            presence: PresenceUpdate::default(),
            last_snapshot_request: 0,
            refreshing: false,
            refresh_again: false,
            connection_token: None,
        };
        tokio::spawn(actor.run());
        SessionHandle { commands, tokens }
    }
}

struct Actor {
    http: ServerHttp,
    tokens: Tokens,
    events: fmpsc::UnboundedSender<SessionEvent>,
    commands: fmpsc::UnboundedReceiver<Command>,
    internal: fmpsc::UnboundedSender<Internal>,
    internal_rx: fmpsc::UnboundedReceiver<Internal>,
    view: SessionView,
    /// The channel to rejoin after reconnecting, with the password used to join it.
    room: Option<(String, Option<String>)>,
    /// Every presence change made on this session, restored after reconnecting.
    presence: PresenceUpdate,
    last_snapshot_request: u64,
    refreshing: bool,
    refresh_again: bool,
    /// The access token the current socket's ticket came from. A newer token means the ticket
    /// should be renewed on the live socket.
    connection_token: Option<String>,
}

/// Why a connection ended.
enum Ended {
    Closed,
    Retry(Error),
    Fatal(Failure, String),
}

fn classify(error: Error) -> Ended {
    match &error {
        Error::Closed { code: Some(4401), .. } => Ended::Fatal(Failure::SignInRequired, "This device was signed out. Sign in again.".into()),
        Error::Closed { code: Some(4403), .. } => Ended::Fatal(Failure::Kicked, "You were removed from the server. You can reconnect in a minute.".into()),
        Error::Server { code: ErrorCode::AuthFailed, .. } => Ended::Fatal(Failure::SignInRequired, error.to_string()),
        Error::ServerOutdated => Ended::Fatal(Failure::ServerOutdated, error.to_string()),
        Error::Trust(_) => Ended::Fatal(Failure::TrustChanged, error.to_string()),
        _ => Ended::Retry(error),
    }
}

fn jittered_backoff(attempt: u32) -> Duration {
    let base = 1000u64 << attempt.min(MAX_BACKOFF_EXPONENT);
    // Full range 50–100% of the step, so many clients don't reconnect in lockstep.
    let jitter = rand::random::<f64>() * 0.5 + 0.5;
    Duration::from_millis((base as f64 * jitter) as u64)
}

impl Actor {
    fn publish(&self) {
        let _ = self.events.unbounded_send(SessionEvent::View(self.view.clone()));
    }

    fn set_phase(&mut self, phase: Phase, error: Option<String>) {
        self.view.phase = phase;
        self.view.error = error;
        if phase != Phase::Online {
            self.view.snapshot = None;
        }
        if phase != Phase::Failed {
            self.view.failure = None;
        }
        self.publish();
    }

    async fn run(mut self) {
        loop {
            self.set_phase(if self.view.attempt == 0 { Phase::Connecting } else { Phase::Reconnecting }, self.view.error.clone());
            let ended = match self.open().await {
                Ok((wire, wire_events, heartbeat)) => {
                    self.view.attempt = 0;
                    self.connected(wire, wire_events, heartbeat).await
                }
                Err(Some(ended)) => ended,
                Err(None) => Ended::Closed,
            };
            match ended {
                Ended::Closed => break,
                Ended::Retry(error) => {
                    self.set_phase(Phase::Reconnecting, Some(error.to_string()));
                    let delay = jittered_backoff(self.view.attempt);
                    self.view.attempt += 1;
                    if !self.wait(Some(delay)).await {
                        break;
                    }
                }
                Ended::Fatal(failure, message) => {
                    self.view.failure = Some(failure);
                    self.view.phase = Phase::Failed;
                    self.view.error = Some(message);
                    self.view.snapshot = None;
                    self.publish();
                    if !self.wait(None).await {
                        break;
                    }
                    self.view.attempt = 0;
                }
            }
        }
        self.set_phase(Phase::Closed, None);
    }

    /// Waits for the delay (or forever) while answering commands. Returns false on close.
    async fn wait(&mut self, delay: Option<Duration>) -> bool {
        let sleep = async {
            match delay {
                Some(delay) => tokio::time::sleep(delay).await,
                None => futures::future::pending().await,
            }
        };
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => return true,
                command = self.commands.next() => match command {
                    None => return false,
                    Some(Command::Close { reply }) => { let _ = reply.send(()); return false; }
                    Some(Command::Reconnect) => return true,
                    Some(other) => reject(other),
                },
            }
        }
    }

    /// Connects and restores state. `Err(None)` means the session was closed meanwhile.
    async fn open(&mut self) -> std::result::Result<(Wire, fmpsc::UnboundedReceiver<WireEvent>, Duration), Option<Ended>> {
        let (tokens, http, presence, room) = (self.tokens.clone(), self.http.clone(), self.presence.clone(), self.room.clone());
        let attempt = async move {
            let token = tokens.access_token().await?;
            let capabilities = http.capabilities(Some(&token)).await?;
            if capabilities.websocket_path != "/api/v1/ws" || capabilities.max_web_socket_bytes == 0 || !capabilities.heartbeat_seconds.is_finite() {
                return Err(Error::Protocol("Unsupported signaling capabilities.".into()));
            }
            if !capabilities.protocol_versions.contains(&PROTOCOL_VERSION) {
                return Err(Error::ServerOutdated);
            }
            let ticket = http.connection_ticket(&token).await?;
            let (wire, events) = Wire::connect(http.origin(), http.trust(), capabilities.max_web_socket_bytes as usize).await?;
            let authenticated = wire.request("connection.authenticate", json!({ "ticket": ticket.ticket, "versions": [PROTOCOL_VERSION] })).await;
            let (request_id, snapshot) = match authenticated {
                Err(error) if error.is_code(ErrorCode::VersionUnsupported) => return Err(Error::ServerOutdated),
                other => other?,
            };
            let mut snapshot: Snapshot = serde_json::from_value(snapshot).map_err(|e| Error::Protocol(format!("Unreadable snapshot: {e}")))?;
            let mut request_id = request_id;
            let mut restore_error = None;
            let mut room_lost = false;
            if !presence.is_empty() {
                if let Err(error) = wire.rpc("presence.set", serde_json::to_value(&presence).unwrap()).await {
                    restore_error = Some(error.to_string());
                }
            }
            if let Some((channel_id, password)) = room {
                let mut payload = json!({ "channelId": channel_id });
                if let Some(password) = password {
                    payload["password"] = json!(password);
                }
                match wire.request("channel.join", payload).await {
                    Ok((id, value)) => {
                        snapshot = serde_json::from_value(value).map_err(|e| Error::Protocol(format!("Unreadable snapshot: {e}")))?;
                        request_id = id;
                    }
                    Err(error @ Error::Server { .. }) => {
                        // The channel is gone or no longer allowed; stay connected without it.
                        room_lost = true;
                        restore_error = Some(error.to_string());
                    }
                    Err(error) => return Err(error),
                }
            }
            let heartbeat = Duration::from_secs_f64(capabilities.heartbeat_seconds.clamp(5.0, 30.0));
            Ok((wire, events, snapshot, request_id, restore_error, room_lost, token, heartbeat))
        };
        // Stay responsive to close while connecting.
        tokio::pin!(attempt);
        let result = loop {
            tokio::select! {
                result = &mut attempt => break result,
                command = self.commands.next() => match command {
                    None => return Err(None),
                    Some(Command::Close { reply }) => { let _ = reply.send(()); return Err(None); }
                    Some(Command::Reconnect) => {}
                    Some(other) => reject(other),
                },
            }
        };
        match result {
            Ok((wire, events, snapshot, request_id, restore_error, room_lost, token, heartbeat)) => {
                if room_lost {
                    self.room = None;
                }
                self.view.generation += 1;
                self.last_snapshot_request = request_id;
                self.connection_token = Some(token);
                self.apply_snapshot(snapshot);
                self.view.phase = Phase::Online;
                self.view.error = restore_error;
                self.view.failure = None;
                self.publish();
                Ok((wire, events, heartbeat))
            }
            Err(error) => Err(Some(classify(error))),
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        // Follow server-side moves, keeping the password only for the channel it was given for.
        self.room = snapshot.channel_id.clone().map(|id| {
            let password = self.room.take().filter(|(previous, _)| *previous == id).and_then(|(_, password)| password);
            (id, password)
        });
        self.view.snapshot = Some(Arc::new(snapshot));
    }

    async fn connected(&mut self, wire: Wire, mut wire_events: fmpsc::UnboundedReceiver<WireEvent>, heartbeat: Duration) -> Ended {
        let generation = self.view.generation;
        let mut next_heartbeat = tokio::time::Instant::now() + heartbeat;
        let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + TICK.min(heartbeat), TICK.min(heartbeat));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (maintenance_tx, mut maintenance_rx) = fmpsc::unbounded::<Result<Option<String>>>();
        let mut maintaining = false;
        self.refreshing = false;
        self.refresh_again = false;
        let ended = loop {
            tokio::select! {
                command = self.commands.next() => match command {
                    None => break Ended::Closed,
                    Some(Command::Close { reply }) => { wire.close(); let _ = reply.send(()); break Ended::Closed; }
                    Some(Command::Reconnect) => {}
                    Some(command) => self.command(&wire, generation, command),
                },
                event = wire_events.next() => match event {
                    Some(WireEvent::Event(event)) => self.event(&wire, generation, event),
                    Some(WireEvent::Closed { code, reason }) => break classify(Error::Closed { code, reason }),
                    None => break Ended::Retry(Error::Closed { code: None, reason: String::new() }),
                },
                internal = self.internal_rx.next() => if let Some(internal) = internal { self.internal(&wire, generation, internal) },
                _ = ticker.tick() => if !maintaining {
                    maintaining = true;
                    let due = tokio::time::Instant::now() >= next_heartbeat;
                    if due { next_heartbeat = tokio::time::Instant::now() + heartbeat; }
                    let (wire, tokens, http, connection_token, done) = (wire.clone(), self.tokens.clone(), self.http.clone(), self.connection_token.clone(), maintenance_tx.clone());
                    tokio::spawn(async move {
                        let _ = done.unbounded_send(maintain(&wire, &tokens, &http, connection_token, due).await);
                    });
                },
                result = maintenance_rx.next() => {
                    maintaining = false;
                    match result {
                        Some(Ok(renewed)) => if renewed.is_some() { self.connection_token = renewed },
                        Some(Err(Error::Server { code: ErrorCode::AuthFailed, message, .. })) => { wire.close(); break Ended::Fatal(Failure::SignInRequired, message); }
                        Some(Err(error)) => { wire.close(); break classify(error); }
                        None => {}
                    }
                },
            }
        };
        // Results still in flight belong to this generation and will be ignored.
        self.connection_token = None;
        ended
    }

    fn command(&mut self, wire: &Wire, generation: u64, command: Command) {
        let wire = wire.clone();
        let internal = self.internal.clone();
        match command {
            Command::Request { kind, payload, generation: expected, channel, reply } => {
                if expected.is_some_and(|expected| expected != generation) {
                    let _ = reply.send(Err(Error::Stale("The server connection changed.")));
                    return;
                }
                if channel.as_deref().is_some_and(|expected| {
                    self.view.snapshot.as_ref().and_then(|view| view.channel_id.as_deref()) != Some(expected)
                }) {
                    let _ = reply.send(Err(Error::Stale("The voice channel changed.")));
                    return;
                }
                tokio::spawn(async move {
                    let _ = reply.send(wire.rpc(&kind, payload).await);
                });
            }
            Command::Join { channel_id, password, reply } => {
                tokio::spawn(async move {
                    let mut payload = json!({ "channelId": channel_id });
                    if let Some(password) = &password {
                        payload["password"] = json!(password);
                    }
                    let result = wire.request("channel.join", payload).await.and_then(|(id, value)| {
                        let snapshot: Snapshot = serde_json::from_value(value).map_err(|e| Error::Protocol(e.to_string()))?;
                        Ok((id, snapshot))
                    });
                    match result {
                        Ok((request_id, snapshot)) => {
                            let shared = Arc::new(snapshot.clone());
                            let _ = internal.unbounded_send(Internal::Joined { generation, channel_id, password });
                            let _ = internal.unbounded_send(Internal::Snapshot { generation, request_id, snapshot });
                            let _ = reply.send(Ok(shared));
                        }
                        Err(error) => {
                            let _ = reply.send(Err(error));
                        }
                    }
                });
            }
            Command::Leave { reply } => {
                tokio::spawn(async move {
                    let result = wire.request("channel.leave", json!({})).await.and_then(|(id, value)| {
                        let snapshot: Snapshot = serde_json::from_value(value).map_err(|e| Error::Protocol(e.to_string()))?;
                        Ok((id, snapshot))
                    });
                    match result {
                        Ok((request_id, snapshot)) => {
                            let shared = Arc::new(snapshot.clone());
                            let _ = internal.unbounded_send(Internal::Left { generation });
                            let _ = internal.unbounded_send(Internal::Snapshot { generation, request_id, snapshot });
                            let _ = reply.send(Ok(shared));
                        }
                        Err(error) => {
                            let _ = reply.send(Err(error));
                        }
                    }
                });
            }
            Command::Presence { update, reply } => {
                tokio::spawn(async move {
                    let result = wire.rpc("presence.set", serde_json::to_value(&update).unwrap()).await;
                    if result.is_ok() {
                        let _ = internal.unbounded_send(Internal::Presence { generation, update });
                    }
                    let _ = reply.send(result.map(|_| ()));
                });
            }
            Command::Reconnect | Command::Close { .. } => unreachable!("handled by the caller"),
        }
    }

    fn event(&mut self, wire: &Wire, generation: u64, event: Event) {
        let Some(snapshot) = self.view.snapshot.clone() else { return };
        if SNAPSHOT_EVENTS.contains(&event.kind.as_str()) {
            self.refresh_snapshot(wire, generation);
        } else if event.kind == "channel.voiceActivity" {
            let channel_id = event.payload["channelId"].as_str().unwrap_or_default();
            let connection_id = event.payload["connectionId"].as_str().unwrap_or_default();
            let speaking = event.payload["speaking"].as_bool().unwrap_or(false);
            let mut next = (*snapshot).clone();
            let mut changed = false;
            let mut update = |members: &mut Vec<crate::protocol::Member>| {
                for member in members.iter_mut().filter(|m| m.connection_id == connection_id && m.speaking != speaking) {
                    member.speaking = speaking;
                    changed = true;
                }
            };
            if next.channel_id.as_deref() == Some(channel_id) {
                update(&mut next.members);
            }
            if let Some(members) = next.channel_members.as_mut().and_then(|all| all.get_mut(channel_id)) {
                update(members);
            }
            if changed {
                self.view.snapshot = Some(Arc::new(next));
                self.publish();
            }
        }
        let _ = self.events.unbounded_send(SessionEvent::Event { generation, connection_id: snapshot.connection_id.clone(), event });
    }

    /// Fetches a fresh snapshot, coalescing bursts of events into at most one extra request.
    fn refresh_snapshot(&mut self, wire: &Wire, generation: u64) {
        if self.refreshing {
            self.refresh_again = true;
            return;
        }
        self.refreshing = true;
        let (wire, internal) = (wire.clone(), self.internal.clone());
        tokio::spawn(async move {
            let message = match wire.request("state.get", json!({})).await {
                Ok((request_id, value)) => match serde_json::from_value::<Snapshot>(value) {
                    Ok(snapshot) => Internal::Snapshot { generation, request_id, snapshot },
                    Err(_) => Internal::SnapshotFailed { generation },
                },
                Err(_) => Internal::SnapshotFailed { generation },
            };
            let _ = internal.unbounded_send(message);
        });
    }

    fn internal(&mut self, wire: &Wire, generation: u64, message: Internal) {
        let from = match &message {
            Internal::Snapshot { generation, .. }
            | Internal::SnapshotFailed { generation }
            | Internal::Joined { generation, .. }
            | Internal::Left { generation }
            | Internal::Presence { generation, .. } => *generation,
        };
        if from != generation {
            return;
        }
        match message {
            Internal::Snapshot { request_id, snapshot, .. } => {
                if request_id > self.last_snapshot_request {
                    self.last_snapshot_request = request_id;
                    self.apply_snapshot(snapshot);
                    self.publish();
                }
                self.snapshot_settled(wire, generation);
            }
            Internal::SnapshotFailed { .. } => self.snapshot_settled(wire, generation),
            Internal::Joined { channel_id, password, .. } => self.room = Some((channel_id, password)),
            Internal::Left { .. } => self.room = None,
            Internal::Presence { update, .. } => self.presence.merge(&update),
        }
    }

    fn snapshot_settled(&mut self, wire: &Wire, generation: u64) {
        // Snapshots from joins also land here; only a state.get clears the in-flight flag.
        if !self.refreshing {
            return;
        }
        self.refreshing = false;
        if std::mem::take(&mut self.refresh_again) {
            self.refresh_snapshot(wire, generation);
        }
    }
}

/// Token refresh, ticket renewal and heartbeat for one tick. Returns the new connection token
/// when the ticket was renewed.
async fn maintain(wire: &Wire, tokens: &Tokens, http: &ServerHttp, connection_token: Option<String>, heartbeat_due: bool) -> Result<Option<String>> {
    let token = tokens.access_token().await?;
    let mut renewed = None;
    if connection_token.as_deref() != Some(token.as_str()) {
        let ticket = http.connection_ticket(&token).await?;
        wire.rpc("connection.renew", json!({ "ticket": ticket.ticket })).await?;
        renewed = Some(token);
    }
    if heartbeat_due {
        wire.rpc("heartbeat", json!({})).await?;
    }
    Ok(renewed)
}

/// Answers a command that arrived while there is no socket.
fn reject(command: Command) {
    match command {
        Command::Request { reply, .. } => drop(reply.send(Err(Error::NotConnected))),
        Command::Join { reply, .. } | Command::Leave { reply } => drop(reply.send(Err(Error::NotConnected))),
        Command::Presence { reply, .. } => drop(reply.send(Err(Error::NotConnected))),
        Command::Reconnect => {}
        Command::Close { reply } => drop(reply.send(())),
    }
}
