//! Owns desktop screen pipelines and bridges their signalling to the active SDK connection.
use std::{
    collections::HashMap,
    sync::{atomic::{AtomicU64, Ordering}, Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{ensure, Context, Result};
use futures::future::BoxFuture;
use korero_screen::{Capture, Frame, FrameFormat, FrameHandler, Options, Publication, Room, RoomKey, ShareStatus, Signaling, Source, SourceKind, Watch, WatchSource};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{ipc::{Channel, Response}, AppHandle, Emitter, State};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::{display, CommandResult};

const MAX_STREAMS: usize = 16;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalRequest {
    id: Uuid,
    room: RoomKey,
    kind: &'static str,
    payload: Value,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "camelCase", deny_unknown_fields)]
pub enum SignalReply {
    Ok { value: Value },
    Error { message: String },
}

type Pending = Arc<Mutex<HashMap<Uuid, (Uuid, oneshot::Sender<SignalReply>)>>>;

struct SdkSignaling {
    owner: Uuid,
    channel: Channel<SignalRequest>,
    pending: Pending,
}

struct InFlight {
    id: Uuid,
    pending: Pending,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.pending.lock().unwrap().remove(&self.id);
    }
}

impl Signaling for SdkSignaling {
    fn request<'a>(&'a self, room: &'a RoomKey, kind: &'static str, payload: Value) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move {
            let (reply, response) = oneshot::channel();
            let id = Uuid::new_v4();
            let request = InFlight { id, pending: self.pending.clone() };
            self.pending.lock().unwrap().insert(id, (self.owner, reply));
            self.channel.send(SignalRequest { id, room: room.clone(), kind, payload })?;
            let outcome = tokio::time::timeout(Duration::from_secs(12), response)
                .await.context("Screen signalling timed out")??;
            drop(request);
            match outcome {
                SignalReply::Ok { value } => Ok(value),
                SignalReply::Error { message } => anyhow::bail!("{message}"),
            }
        })
    }
}

#[derive(Default)]
struct Frames {
    sequence: AtomicU64,
    delivered: AtomicU64,
    latest: Mutex<Option<Vec<u8>>>,
}

impl Frames {
    fn callback(self: &Arc<Self>) -> FrameHandler {
        let mailbox = self.clone();
        Arc::new(move |frame| {
            let Frame::Rgba { width, height, bytes } = frame else { return; };
            let seq = mailbox.sequence.fetch_add(1, Ordering::Relaxed) + 1;
            let mut packet = Vec::with_capacity(16 + bytes.len());
            packet.extend_from_slice(&seq.to_le_bytes());
            packet.extend_from_slice(&width.to_le_bytes());
            packet.extend_from_slice(&height.to_le_bytes());
            packet.extend_from_slice(&bytes);
            mailbox.latest.lock().unwrap().replace(packet);
        })
    }

    fn take(&self) -> Vec<u8> {
        let packet = self.latest.lock().unwrap().take();
        if packet.is_some() { self.delivered.fetch_add(1, Ordering::Relaxed); }
        packet.unwrap_or_default()
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum ScreenEvent {
    CaptureEnded { id: Uuid, error: String },
    Publication { room_id: Uuid, revision: Uuid, status: ShareStatus },
    Stats { room_id: Uuid, revision: Uuid, stats: korero_screen::ShareStats },
    WatchStatus { room_id: Uuid, error: Option<String>, stream_errors: HashMap<String, String> },
}

fn emit(app: &AppHandle, event: ScreenEvent) {
    let _ = app.emit_to("main", "korero:screen", event);
}

struct Captured {
    scope: RoomKey,
    frames: Arc<Frames>,
    capture: Option<Arc<Capture>>,
    _stop: oneshot::Sender<()>,
}

struct Published {
    capture_id: Uuid,
    revision: Uuid,
    pipeline: Publication,
    _stop_events: oneshot::Sender<()>,
}

struct Subscription {
    frames: Arc<Frames>,
    callback: FrameHandler,
}

struct MediaRoom {
    scope: RoomKey,
    room: Room,
    publication: Option<Published>,
    watch: Option<Watch>,
    streams: HashMap<Uuid, Subscription>,
}

#[derive(Default)]
struct Inner {
    sources: HashMap<Uuid, Source>,
    listed_at: Option<Instant>,
    captures: HashMap<Uuid, Captured>,
    rooms: HashMap<Uuid, MediaRoom>,
}

#[derive(Clone, Default)]
pub struct ScreenState {
    inner: Arc<Mutex<Inner>>,
    pending: Pending,
}

impl ScreenState {
    pub fn clear(&self) {
        *self.inner.lock().unwrap() = Inner::default();
    }

    fn remove_capture(&self, id: Uuid) {
        let mut inner = self.inner.lock().unwrap();
        inner.captures.remove(&id);
        for room in inner.rooms.values_mut() {
            if room.publication.as_ref().is_some_and(|entry| entry.capture_id == id) {
                room.publication = None;
            }
        }
    }
}

fn validate_scope(scope: &RoomKey) -> Result<()> {
    Uuid::parse_str(&scope.channel_id).context("Invalid voice channel")?;
    Uuid::parse_str(&scope.connection_id).context("Invalid server connection")?;
    Ok(())
}

#[tauri::command]
pub async fn screen_capabilities() -> CommandResult<korero_screen::Capabilities> {
    korero_screen::capabilities().map_err(display)
}

#[derive(Serialize)]
pub struct SourceInfo {
    id: Uuid,
    name: String,
    kind: &'static str,
}

#[tauri::command]
pub async fn screen_sources(state: State<'_, ScreenState>) -> CommandResult<Vec<SourceInfo>> {
    let sources = korero_screen::list_sources().await.map_err(display)?;
    let mut inner = state.inner.lock().unwrap();
    inner.sources.clear();
    inner.listed_at = Some(Instant::now());
    Ok(sources.into_iter().take(512).map(|source| {
        let id = Uuid::new_v4();
        let kind = match source.kind {
            SourceKind::Display => "screen",
            SourceKind::Window => "window",
            SourceKind::Portal => "portal",
        };
        let info = SourceInfo { id, name: source.label.clone(), kind };
        inner.sources.insert(id, source);
        info
    }).collect())
}

#[tauri::command]
pub async fn screen_capture_open(
    app: AppHandle, state: State<'_, ScreenState>, scope: RoomKey, source_id: Uuid, id: Uuid,
) -> CommandResult<()> {
    async {
        validate_scope(&scope)?;
        let (stop, mut stopped) = oneshot::channel();
        let frames = Arc::new(Frames::default());
        let source = {
            let mut inner = state.inner.lock().unwrap();
            ensure!(inner.captures.len() < MAX_STREAMS && !inner.captures.contains_key(&id), "Too many screen captures");
            ensure!(inner.listed_at.is_some_and(|instant| instant.elapsed() < Duration::from_secs(180)), "Choose a capture source again");
            let source = inner.sources.remove(&source_id).context("The capture source is unavailable")?;
            inner.captures.insert(id, Captured { scope, frames: frames.clone(), capture: None, _stop: stop });
            source
        };
        let capture = tokio::select! {
            _ = &mut stopped => anyhow::bail!("Screen capture was cancelled"),
            result = korero_screen::open_source_with_format(source, FrameFormat::Rgba, frames.callback()) => result,
        };
        let capture = match capture {
            Ok(capture) => capture,
            Err(error) => { state.remove_capture(id); return Err(error); }
        };
        let mut errors = capture.errors();
        state.inner.lock().unwrap().captures.get_mut(&id).context("Screen capture was cancelled")?.capture = Some(capture);
        let state = state.inner().clone();
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = stopped => {}
                error = errors.wait_for(Option::is_some) => {
                    let error = error.ok().and_then(|error| error.clone()).unwrap_or_else(|| "Screen capture ended".into());
                    state.remove_capture(id);
                    emit(&app, ScreenEvent::CaptureEnded { id, error });
                }
            }
        });
        Ok(())
    }.await.map_err(display)
}

#[tauri::command]
pub fn screen_capture_close(id: Uuid, state: State<'_, ScreenState>) {
    state.remove_capture(id);
}

#[tauri::command]
pub fn screen_capture_preview(id: Uuid, visible: bool, state: State<'_, ScreenState>) {
    if let Some(capture) = state.inner.lock().unwrap().captures.get(&id).and_then(|entry| entry.capture.as_ref()) {
        capture.show_preview(visible);
    }
}

#[tauri::command]
pub fn screen_open_room(id: Uuid, scope: RoomKey, signaling: Channel<SignalRequest>, state: State<'_, ScreenState>) -> CommandResult<()> {
    (|| {
        validate_scope(&scope)?;
        let mut inner = state.inner.lock().unwrap();
        ensure!(inner.rooms.len() < MAX_STREAMS + 2 && !inner.rooms.contains_key(&id), "Too many screen sessions");
        let adapter = SdkSignaling { owner: id, channel: signaling, pending: state.pending.clone() };
        let room = Room::new(Arc::new(adapter), scope.clone());
        inner.rooms.insert(id, MediaRoom { scope, room, publication: None, watch: None, streams: HashMap::new() });
        Ok(())
    })().map_err(display)
}

#[tauri::command]
pub fn screen_signal_reply(room_id: Uuid, id: Uuid, reply: SignalReply, state: State<'_, ScreenState>) -> CommandResult<()> {
    let mut pending = state.pending.lock().unwrap();
    if pending.get(&id).is_some_and(|(owner, _)| *owner == room_id) {
        let (_, sender) = pending.remove(&id).unwrap();
        let _ = sender.send(reply);
    }
    Ok(())
}

#[tauri::command]
pub fn screen_close_room(id: Uuid, state: State<'_, ScreenState>) {
    state.inner.lock().unwrap().rooms.remove(&id);
}

#[tauri::command]
pub async fn screen_publish(
    room_id: Uuid, capture_id: Uuid, revision: Uuid, options: Options, app: AppHandle, state: State<'_, ScreenState>,
) -> CommandResult<String> {
    async {
        let (mut status, mut stats, mut stop_events) = {
            let mut inner = state.inner.lock().unwrap();
            let capture = inner.captures.get(&capture_id).context("Screen capture ended")?;
            let scope = capture.scope.clone();
            let capture = capture.capture.clone().context("Screen capture is still starting")?;
            let room = inner.rooms.get_mut(&room_id).context("Screen session ended")?;
            ensure!(room.scope == scope, "The active channel changed");
            room.publication = None;
            let pipeline = korero_screen::publish(room.room.clone(), capture, options)?;
            let status = pipeline.status.clone();
            let stats = pipeline.stats.clone();
            let (stop, stopped) = oneshot::channel();
            room.publication = Some(Published { capture_id, revision, pipeline, _stop_events: stop });
            (status, stats, stopped)
        };
        let mut first = status.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let latest = status.borrow_and_update().clone();
                emit(&app, ScreenEvent::Publication { room_id, revision, status: latest.clone() });
                if matches!(latest, ShareStatus::Ended { .. }) { break; }
                tokio::select! {
                    _ = &mut stop_events => break,
                    result = status.changed() => { if result.is_err() { break; } }
                    Ok(()) = stats.changed() => {
                        emit(&app, ScreenEvent::Stats { room_id, revision, stats: stats.borrow_and_update().clone() });
                    }
                }
            }
        });
        let ready = tokio::time::timeout(Duration::from_secs(40), first.wait_for(|status| !matches!(status, ShareStatus::Connecting))).await;
        if let Ok(Ok(status)) = ready {
            match &*status {
                ShareStatus::Live { producer_id, .. } => return Ok(producer_id.clone()),
                ShareStatus::Ended { error } => anyhow::bail!("{error}"),
                ShareStatus::Connecting => unreachable!(),
            }
        }
        remove_publication(&state, room_id, revision);
        anyhow::bail!("The screen share did not connect")
    }.await.map_err(display)
}

fn remove_publication(state: &ScreenState, room_id: Uuid, revision: Uuid) {
    let mut inner = state.inner.lock().unwrap();
    if let Some(room) = inner.rooms.get_mut(&room_id) {
        if room.publication.as_ref().is_some_and(|entry| entry.revision == revision) {
            room.publication = None;
        }
    }
}

#[tauri::command]
pub fn screen_unpublish(room_id: Uuid, revision: Uuid, state: State<'_, ScreenState>) {
    remove_publication(&state, room_id, revision);
}

#[tauri::command]
pub fn screen_volume(room_id: Uuid, volume: u32, state: State<'_, ScreenState>) -> CommandResult<()> {
    if volume > 100 { return Err("Invalid screen audio volume".into()); }
    if let Some(entry) = state.inner.lock().unwrap().rooms.get(&room_id).and_then(|room| room.publication.as_ref()) {
        entry.pipeline.set_volume(volume);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WatchConfig {
    producer_id: Uuid,
    audio_producer_id: Option<Uuid>,
    volume: u32,
}

#[tauri::command]
pub async fn screen_watch(room_id: Uuid, sources: Vec<WatchConfig>, app: AppHandle, state: State<'_, ScreenState>) -> CommandResult<()> {
    (|| {
        ensure!(sources.len() <= MAX_STREAMS && sources.iter().all(|source| source.volume <= 100), "Invalid screen subscriptions");
        let mut inner = state.inner.lock().unwrap();
        let room = inner.rooms.get_mut(&room_id).context("Screen session ended")?;
        let mut old = std::mem::take(&mut room.streams);
        let desired = sources.into_iter().map(|source| {
            let entry = old.remove(&source.producer_id).unwrap_or_else(|| {
                let frames = Arc::new(Frames::default());
                let callback = frames.callback();
                Subscription { frames, callback }
            });
            let watch = WatchSource {
                producer_id: source.producer_id.to_string(),
                audio_producer_id: source.audio_producer_id.map(|id| id.to_string()),
                frames: entry.callback.clone(),
                format: FrameFormat::Rgba,
                volume: source.volume,
            };
            room.streams.insert(source.producer_id, entry);
            watch
        }).collect::<Vec<_>>();
        if desired.is_empty() {
            room.watch = None;
        } else if let Some(watch) = &room.watch {
            watch.set_sources(desired);
        } else {
            let watch = korero_screen::watch(room.room.clone(), desired);
            let mut status = watch.status.clone();
            room.watch = Some(watch);
            tauri::async_runtime::spawn(async move {
                while status.changed().await.is_ok() {
                    let status = status.borrow_and_update().clone();
                    emit(&app, ScreenEvent::WatchStatus { room_id, error: status.error, stream_errors: status.stream_errors });
                }
            });
        }
        Ok(())
    })().map_err(display)
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum FrameSource {
    Capture { id: Uuid },
    Watch { room_id: Uuid, id: Uuid },
}

#[tauri::command]
pub fn screen_frame(source: FrameSource, state: State<'_, ScreenState>) -> Response {
    let frames = {
        let inner = state.inner.lock().unwrap();
        match source {
            FrameSource::Capture { id } => inner.captures.get(&id).map(|entry| entry.frames.clone()),
            FrameSource::Watch { room_id, id } => inner.rooms.get(&room_id)
                .and_then(|room| room.streams.get(&id)).map(|entry| entry.frames.clone()),
        }
    };
    Response::new(frames.map_or_else(Vec::new, |frames| frames.take()))
}
