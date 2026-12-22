//! Session and UI state for screen sharing. Capture, WebRTC and rendering each have their own
//! bounded update path, so a busy window never blocks a native media callback.

mod camera;
mod popout;
mod video;
mod view;

use crate::i18n::t;
use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};

use gpui::{Context, Entity, Task, Window, WindowId};
use korero_client::{Event, Origin, Phase, ScreenShare, Snapshot};
use korero_screen::{
    Capture, FrameHandler, Options, Publication, Room, ShareStatus, Source, SourceKind, Watch, WatchSource,
};
use tokio::task::AbortHandle;

use crate::{
    app::{KoreroApp, Modal, TextField},
    state::{
        prefs::{self, ScreenCapture},
        runtime::runtime,
        LiveServer,
    },
};

use self::video::Video;

#[derive(Clone, PartialEq, Eq)]
struct Scope {
    origin: Origin,
    generation: u64,
    connection: String,
    channel: String,
}

struct Preview {
    source: String,
    kind: SourceKind,
    capture: Arc<Capture>,
    video: Entity<Video>,
}

struct Draft {
    id: usize,
    settings: ScreenCapture,
    preview: Option<Preview>,
    sources: Vec<Source>,
    opening: Option<AbortHandle>,
    error: Option<String>,
}

impl Drop for Draft {
    fn drop(&mut self) {
        if let Some(opening) = &self.opening {
            opening.abort();
        }
    }
}

struct Publishing {
    preview: Preview,
    publication: Publication,
    status: ShareStatus,
    audio: Option<StreamAudio>,
    seen: bool,
    _updates: Task<()>,
}

struct Watching {
    view: Entity<Video>,
    frames: FrameHandler,
    audio: StreamAudio,
}

#[derive(Clone, Copy)]
struct StreamAudio {
    volume: u32,
    muted: bool,
}

impl StreamAudio {
    fn level(self) -> u32 {
        if self.muted { 0 } else { self.volume }
    }
}

struct Receiver {
    watch: Watch,
    _updates: Task<()>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Tile {
    Own(usize),
    Remote(String),
}

struct Fullscreen {
    tile: Tile,
    owns_fullscreen: bool,
    window: WindowId,
}

#[derive(Default)]
pub(crate) struct ScreenUi {
    scope: Option<Scope>,
    draft: Option<Draft>,
    publishing: BTreeMap<usize, Publishing>,
    watching: BTreeMap<String, Watching>,
    receiver: Option<Receiver>,
    serial: usize,
    receive_serial: usize,
    issue: Option<String>,
    stream_errors: std::collections::HashMap<String, String>,
    fullscreen: Option<Fullscreen>,
    spotlight: Option<Tile>,
    hidden: BTreeSet<Tile>,
    popout: Option<popout::Popout>,
    main_active: bool,
    preview_hidden: bool,
    camera: camera::CameraUi,
}

impl KoreroApp {
    fn screen_room(&self) -> Option<(&LiveServer, &Snapshot, Scope)> {
        let server = self.live.as_ref()?.servers.get(self.voice_server()?)?;
        let view = server.view.as_ref().filter(|view| view.phase == Phase::Online)?;
        let snapshot = view.snapshot.as_deref()?;
        Some((
            server,
            snapshot,
            Scope {
                origin: server.saved.origin.clone(),
                generation: view.generation,
                connection: snapshot.connection_id.clone(),
                channel: snapshot.channel_id.clone()?,
            },
        ))
    }

    fn screen_signal(&self) -> Option<Room> {
        let (server, _, scope) = self.screen_room()?;
        Some(Room::new(server.session.clone()?, scope.generation, scope.channel))
    }

    fn may_share_screen(&self) -> bool {
        self.screen_share_blocker().is_none()
    }

    /// Why sharing is unavailable, shown on the disabled Screenshare button.
    pub(crate) fn screen_share_blocker(&self) -> Option<&'static str> {
        let Some((_, snapshot, scope)) = self.screen_room() else {
            return Some(t("native.screen.joinVoiceChannelToShare"));
        };
        if !self
            .focused_live()
            .is_some_and(|server| server.saved.origin == scope.origin)
        {
            return Some(t("native.screen.switchToServerYoureIn"));
        }
        if !snapshot.can_share_screen {
            return Some(t("native.screen.youDontHavePermissionTo"));
        }
        match snapshot.me() {
            Some(member) if member.admin_muted => Some(t("native.screen.youCantShareWhileServer")),
            Some(member) if !member.can_receive() => Some(t("native.screen.undeafenAndLeaveAfkTo")),
            Some(_) => None,
            None => Some(t("native.screen.joinVoiceChannelToShare")),
        }
    }

    fn screen_snapshot(&self) -> Option<&Snapshot> {
        self.screen_room().map(|(_, snapshot, _)| snapshot)
    }

    pub(crate) fn sync_screens(&mut self, cx: &mut Context<Self>) {
        let scope = self.screen_room().map(|(_, _, scope)| scope);
        if self.screen.scope != scope {
            self.clear_screens(cx);
            self.screen.scope = scope;
        }
        let Some(snapshot) = self.screen_snapshot() else { return };
        let can_receive = snapshot.me().is_some_and(|member| member.can_receive());
        let can_publish = snapshot.can_share_screen
            && snapshot
                .me()
                .is_some_and(|member| member.can_receive() && !member.admin_muted);
        let shares = snapshot.screens.clone().unwrap_or_default();
        if can_publish {
            self.screen.publishing.retain(|_, entry| {
                let ShareStatus::Live { producer_id, .. } = &entry.status else {
                    return true;
                };
                let present = shares.iter().any(|share| share.producer_id == *producer_id);
                if present {
                    entry.seen = true;
                }
                present || !entry.seen
            });
        } else {
            self.screen.publishing.clear();
        }
        if self.live.is_some() && !self.may_share_screen() && self.modal == Some(Modal::ScreenShare) {
            self.modal = None;
            self.close_screen_setup();
            cx.notify();
        }
        self.screen
            .watching
            .retain(|producer, _| can_receive && shares.iter().any(|share| &share.producer_id == producer));
        self.screen.hidden.retain(|tile| match tile {
            Tile::Own(id) => self.screen.publishing.contains_key(id),
            Tile::Remote(id) => shares.iter().any(|share| share.producer_id == *id),
        });
        self.refresh_screen_receiver(&shares, cx);
        self.sync_cameras(cx);
    }

    pub(crate) fn screen_event(&mut self, origin: &Origin, generation: u64, event: &Event, cx: &mut Context<Self>) {
        let Some(scope) = &self.screen.scope else { return };
        if scope.origin != *origin
            || scope.generation != generation
            || event.payload["channelId"].as_str() != Some(scope.channel.as_str())
        {
            return;
        }
        match event.kind.as_str() {
            "media.screenTransportFailed" => {
                let Some(id) = event.payload["transportId"].as_str() else {
                    return;
                };
                let before = self.screen.publishing.len();
                self.screen.publishing.retain(
                    |_, entry| !matches!(&entry.status, ShareStatus::Live { transport_id, .. } if transport_id == id),
                );
                if self
                    .screen
                    .receiver
                    .as_ref()
                    .is_some_and(|entry| entry.watch.status.borrow().transport_id.as_deref() == Some(id))
                {
                    self.screen.receiver = None;
                    self.screen.watching.clear();
                    self.screen.issue = Some(t("native.screen.screenShareConnectionWasLost").into());
                } else if self.screen.publishing.len() != before {
                    self.screen.issue = Some(t("native.screen.screenShareConnectionWasLost").into());
                }
                cx.notify();
            }
            "media.cameraTransportFailed" => {
                if let Some(id) = event.payload["transportId"].as_str() {
                    self.camera_transport_failed(id);
                    cx.notify();
                }
            }
            "media.reset" => {
                self.clear_screens(cx);
                self.screen.issue = Some(t("native.screen.serverRestartedItsMediaWorker").into());
                cx.notify();
            }
            _ => {}
        }
    }

    pub(crate) fn clear_screens(&mut self, cx: &mut Context<Self>) {
        self.close_screen_popout(cx);
        self.screen.publishing.clear();
        self.screen.watching.clear();
        self.screen.receiver = None;
        self.screen.stream_errors.clear();
        self.screen.hidden.clear();
        self.screen.spotlight = None;
        self.screen.issue = None;
        self.clear_cameras();
        if self.modal == Some(Modal::ScreenShare) {
            self.modal = None;
            self.close_screen_setup();
            cx.notify();
        }
    }

    pub(crate) fn open_screen_setup(&mut self, cx: &mut Context<Self>) {
        self.sync_screens(cx);
        if self.live.is_some() && !self.may_share_screen() {
            return;
        }
        self.screen.serial += 1;
        let settings = self.prefs.screen_capture;
        self.form
            .insert(TextField::ScreenBitrate, settings.video_kbps.to_string());
        self.screen.draft = Some(Draft {
            id: self.screen.serial,
            settings,
            preview: None,
            sources: Vec::new(),
            opening: None,
            error: None,
        });
        self.open_modal(Modal::ScreenShare, cx);
    }

    pub(crate) fn close_screen_setup(&mut self) {
        self.screen.draft = None;
        self.form.remove(&TextField::ScreenBitrate);
        if self.active_field == Some(TextField::ScreenBitrate) {
            self.active_field = None;
        }
    }

    pub(crate) fn screen_picker_open(&self) -> bool {
        self.screen
            .draft
            .as_ref()
            .is_some_and(|draft| !draft.sources.is_empty())
    }

    pub(crate) fn close_screen_picker(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.screen_picker_open() {
            return false;
        }
        if let Some(draft) = &mut self.screen.draft {
            draft.sources.clear();
        }
        cx.notify();
        true
    }

    fn choose_screen_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.screen.draft.as_mut().filter(|draft| draft.opening.is_none()) else {
            return;
        };
        let id = draft.id;
        draft.error = None;
        let list = runtime().spawn(korero_screen::list_sources());
        draft.opening = Some(list.abort_handle());
        cx.spawn_in(window, async move |this, cx| {
            let result = list.await.map_err(anyhow::Error::from).and_then(|result| result);
            let _ = this.update_in(cx, |app, _, cx| {
                let Some(draft) = app.screen.draft.as_mut().filter(|draft| draft.id == id) else {
                    return;
                };
                draft.opening = None;
                match result {
                    Ok(mut sources) if sources.len() == 1 && sources[0].kind == SourceKind::Portal => {
                        app.preview_source(sources.remove(0), cx);
                    }
                    Ok(sources) if !sources.is_empty() => draft.sources = sources,
                    Ok(_) => draft.error = Some(t("native.screen.noScreensOrWindowsAre").into()),
                    Err(error) => draft.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn preview_source(&mut self, source: Source, cx: &mut Context<Self>) {
        let Some(draft) = self.screen.draft.as_mut().filter(|draft| draft.opening.is_none()) else {
            return;
        };
        let id = draft.id;
        draft.sources.clear();
        draft.error = None;
        let (video, frames) = Video::new(cx);
        let label = source.label.clone();
        let kind = source.kind;
        let opening = runtime().spawn(korero_screen::open_source(source, frames));
        draft.opening = Some(opening.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = opening.await.map_err(anyhow::Error::from).and_then(|result| result);
            let _ = this.update(cx, |app, cx| {
                let Some(draft) = app.screen.draft.as_mut().filter(|draft| draft.id == id) else {
                    return;
                };
                draft.opening = None;
                match result {
                    Ok(capture) => {
                        let mut errors = capture.errors();
                        let source = Arc::downgrade(&capture);
                        draft.preview = Some(Preview {
                            source: label,
                            kind,
                            capture,
                            video,
                        });
                        cx.spawn(async move |this, cx| {
                            let error = errors
                                .wait_for(Option::is_some)
                                .await
                                .ok()
                                .and_then(|error| error.clone());
                            if let Some(error) = error {
                                let _ = this.update(cx, |app, cx| {
                                    if let Some(draft) = app.screen.draft.as_mut().filter(|draft| {
                                        draft.id == id
                                            && draft
                                                .preview
                                                .as_ref()
                                                .is_some_and(|preview| Arc::downgrade(&preview.capture).ptr_eq(&source))
                                    }) {
                                        // A replaced preview closes its error channel without a capture error.
                                        draft.preview = None;
                                        draft.error = Some(error);
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                    }
                    Err(error) => draft.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn start_screen_share(&mut self, cx: &mut Context<Self>) {
        if !self.may_share_screen() {
            return;
        }
        let Some(room) = self.screen_signal() else { return };
        let bitrate = self
            .form
            .get(&TextField::ScreenBitrate)
            .and_then(|text| text.trim().parse::<u32>().ok());
        let Some(draft) = self.screen.draft.as_mut() else {
            return;
        };
        if draft.opening.is_some() || !draft.sources.is_empty() {
            return;
        }
        let Some(preview) = &draft.preview else { return };
        let Some(bitrate) = bitrate.filter(|bitrate| (500..=12_000).contains(bitrate)) else {
            draft.error = Some(t("native.screen.enterVideoBitrateBetween500").into());
            cx.notify();
            return;
        };
        draft.settings.video_kbps = bitrate;
        let settings = draft.settings;
        let options = Options {
            height: settings.height,
            fps: settings.fps,
            bitrate: bitrate * 1000,
            codec: match self.prefs.screen_codec {
                prefs::Codec::Auto => None,
                prefs::Codec::H264 => Some(korero_screen::Codec::H264),
                prefs::Codec::Vp8 => Some(korero_screen::Codec::Vp8),
            },
            audio: settings.system_audio.then_some(korero_screen::AudioOptions {
                bitrate: settings.audio_kbps * 1000,
                volume: settings.audio_volume,
            }),
        };
        let result = {
            let _runtime = runtime().enter();
            korero_screen::publish(room, preview.capture.clone(), options)
        };
        let publication = match result {
            Ok(publication) => publication,
            Err(error) => {
                draft.error = Some(format!("{error:#}"));
                cx.notify();
                return;
            }
        };
        let preview = draft.preview.take().unwrap();
        preview.capture.show_preview(!self.screen.preview_hidden);
        let id = draft.id;
        let mut statuses = publication.status.clone();
        let task = cx.spawn(async move |this, cx| loop {
            let status = statuses.borrow_and_update().clone();
            if this
                .update(cx, |app, cx| {
                    if let ShareStatus::Ended(error) = status {
                        app.screen.publishing.remove(&id);
                        app.screen.issue = Some(error);
                    } else if let Some(entry) = app.screen.publishing.get_mut(&id) {
                        entry.status = status;
                        if matches!(entry.status, ShareStatus::Live { .. }) {
                            entry.seen = false;
                        }
                    }
                    cx.notify();
                })
                .is_err()
                || statuses.changed().await.is_err()
            {
                break;
            }
        });
        self.screen.issue = None;
        self.screen.publishing.insert(
            id,
            Publishing {
                preview,
                publication,
                status: ShareStatus::Connecting,
                audio: settings.system_audio.then_some(StreamAudio { volume: settings.audio_volume, muted: false }),
                seen: false,
                _updates: task,
            },
        );
        self.update_prefs(|prefs| prefs.screen_capture = settings, cx);
        self.close_modal(cx);
    }

    fn toggle_screen_watch(&mut self, share: ScreenShare, window: &Window, cx: &mut Context<Self>) {
        self.screen.issue = None;
        self.screen.stream_errors.remove(&share.producer_id);
        let tile = Tile::Remote(share.producer_id.clone());
        if self.screen.watching.remove(&share.producer_id).is_none() {
            if !self.screen_snapshot().and_then(Snapshot::me).is_some_and(|member| member.can_receive()) {
                return;
            }
            let (view, frames) = Video::new(cx);
            self.screen.watching.insert(
                share.producer_id,
                Watching {
                    view,
                    frames,
                    audio: StreamAudio { volume: 100, muted: false },
                },
            );
        } else {
            self.clear_screen_tile_focus(&tile, window, cx);
        }
        self.refresh_current_screen_receiver(cx);
        cx.notify();
    }

    fn refresh_current_screen_receiver(&mut self, cx: &mut Context<Self>) {
        let shares = self
            .screen_snapshot()
            .and_then(|snapshot| snapshot.screens.clone())
            .unwrap_or_default();
        self.refresh_screen_receiver(&shares, cx);
    }

    fn screen_tile_audio(&self, tile: &Tile) -> Option<StreamAudio> {
        match tile {
            Tile::Own(id) => self.screen.publishing.get(id)?.audio,
            Tile::Remote(id) => {
                let shares = self.screen_snapshot()?.screens.as_ref()?;
                shares.iter().any(|share| share.producer_id == *id && share.audio_producer_id.is_some())
                    .then(|| self.screen.watching.get(id).map(|watch| watch.audio)).flatten()
            }
        }
    }

    fn edit_screen_audio(&mut self, tile: &Tile, edit: impl FnOnce(&mut StreamAudio), cx: &mut Context<Self>) {
        match tile {
            Tile::Own(id) => {
                let Some(share) = self.screen.publishing.get_mut(id) else { return };
                let Some(audio) = &mut share.audio else { return };
                edit(audio);
                share.publication.set_volume(audio.level());
            }
            Tile::Remote(id) => {
                let Some(watch) = self.screen.watching.get_mut(id) else { return };
                edit(&mut watch.audio);
                self.refresh_current_screen_receiver(cx);
            }
        }
        cx.notify();
    }

    fn clear_screen_tile_focus(&mut self, tile: &Tile, window: &Window, cx: &mut Context<Self>) {
        if self.screen.spotlight.as_ref() == Some(tile) {
            self.screen.spotlight = None;
        }
        if self.screen.fullscreen.as_ref().is_some_and(|entry| &entry.tile == tile) {
            self.exit_screen_fullscreen(window, cx);
        }
    }

    fn stop_screen_publication(&mut self, id: usize, window: &Window, cx: &mut Context<Self>) {
        self.screen.publishing.remove(&id);
        self.screen.hidden.remove(&Tile::Own(id));
        self.clear_screen_tile_focus(&Tile::Own(id), window, cx);
        cx.notify();
    }

    fn refresh_screen_receiver(&mut self, shares: &[ScreenShare], cx: &mut Context<Self>) {
        let sources: Vec<_> = shares
            .iter()
            .filter_map(|share| {
                let watch = self.screen.watching.get(&share.producer_id)?;
                Some(WatchSource {
                    producer_id: share.producer_id.clone(),
                    audio_producer_id: share.audio_producer_id.clone(),
                    frames: watch.frames.clone(),
                    volume: watch.audio.level(),
                })
            })
            .collect();
        if sources.is_empty() {
            if let Some(receiver) = &self.screen.receiver {
                receiver.watch.set_sources(sources);
            }
            self.screen.stream_errors.clear();
            return;
        }
        if let Some(receiver) = &self.screen.receiver {
            receiver.watch.set_sources(sources);
            return;
        }
        let Some(room) = self.screen_signal() else { return };
        let _runtime = runtime().enter();
        let watch = korero_screen::watch(room, sources);
        self.screen.receive_serial += 1;
        let id = self.screen.receive_serial;
        let mut statuses = watch.status.clone();
        let task = cx.spawn(async move |this, cx| {
            while statuses.changed().await.is_ok() {
                let status = statuses.borrow_and_update().clone();
                if this
                    .update(cx, |app, cx| {
                        if app.screen.receive_serial == id {
                            if let Some(error) = status.error {
                                app.screen.issue = Some(error);
                                app.screen.receiver = None;
                                app.screen.watching.clear();
                            } else {
                                app.screen.stream_errors = status.stream_errors;
                            }
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.screen.receiver = Some(Receiver { watch, _updates: task });
    }

    pub(crate) fn update_screen_preview(&mut self, active: bool) {
        self.screen.main_active = active;
        self.refresh_screen_preview();
    }

    fn refresh_screen_preview(&mut self) {
        let active = self.screen.main_active || self.screen.popout.as_ref().is_some_and(|popout| popout.active);
        let hidden = !active && self.prefs.hide_preview_in_background;
        if self.screen.preview_hidden == hidden {
            return;
        }
        self.screen.preview_hidden = hidden;
        for entry in self.screen.publishing.values() {
            entry.preview.capture.show_preview(!hidden);
        }
    }

    pub(crate) fn set_screen_volume(&mut self, volume: u32) {
        if let Some(draft) = &mut self.screen.draft {
            draft.settings.audio_volume = volume;
        }
    }

    pub(crate) fn screen_volume(&self) -> u32 {
        self.screen
            .draft
            .as_ref()
            .map_or(100, |draft| draft.settings.audio_volume)
    }

    fn fullscreen_screen(&mut self, tile: Tile, window: &Window, cx: &mut Context<Self>) {
        let owns_fullscreen = self.prefs.fullscreen == prefs::Fullscreen::Screen && !window.is_fullscreen();
        if owns_fullscreen {
            window.toggle_fullscreen();
        }
        self.screen.fullscreen = Some(Fullscreen { tile, owns_fullscreen, window: window.window_handle().window_id() });
        cx.notify();
    }

    pub(crate) fn exit_screen_fullscreen(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(fullscreen) = self.screen.fullscreen.take_if(|view| view.window == window.window_handle().window_id()) else {
            return false;
        };
        if fullscreen.owns_fullscreen && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        cx.notify();
        true
    }
}
