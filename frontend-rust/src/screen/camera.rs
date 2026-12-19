//! Camera video (`ScreenSharing.svelte` with `source="camera"`): a preview dialog, one published
//! camera per connection, and watching one other member's camera at a time, as the server allows.
//! Cameras use their own transports, so they never take a screen share's place.

use crate::i18n::{t, t_with};
use std::sync::Arc;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Task};
use korero_screen::{Camera, Capture, FrameHandler, Options, Publication, Room, ShareStatus, Watch, WatchSource};
use tokio::task::AbortHandle;

use super::{video::Video, Receiver};
use crate::{
    app::{KoreroApp, Modal, TextField},
    components::{Button, DialogActions, Field, Hint, Select},
    state::{prefs::{self, CameraCapture}, runtime::runtime},
    theme::*,
    ui,
};

const HEIGHTS: [u32; 4] = [360, 480, 720, 1080];
const FPS: [u32; 4] = [5, 15, 30, 60];
/// The server caps camera video at 6 Mbps.
const BITRATE_KBPS: std::ops::RangeInclusive<u32> = 200..=6000;

struct CameraPreview {
    capture: Arc<Capture>,
    video: Entity<Video>,
}

struct CameraDraft {
    id: usize,
    settings: CameraCapture,
    cameras: Vec<Camera>,
    /// Index into `cameras` of the one previewing.
    selected: Option<usize>,
    preview: Option<CameraPreview>,
    opening: Option<AbortHandle>,
    error: Option<String>,
}

impl Drop for CameraDraft {
    fn drop(&mut self) {
        if let Some(opening) = &self.opening {
            opening.abort();
        }
    }
}

struct CameraShare {
    preview: CameraPreview,
    _publication: Publication,
    status: ShareStatus,
    /// Set once the server lists the camera, so its later absence means it closed.
    seen: bool,
    _updates: Task<()>,
}

struct CameraWatch {
    producer_id: String,
    view: Entity<Video>,
    frames: FrameHandler,
}

#[derive(Default)]
pub(crate) struct CameraUi {
    serial: usize,
    draft: Option<CameraDraft>,
    publishing: Option<CameraShare>,
    watching: Option<CameraWatch>,
    receiver: Option<Receiver>,
    receive_serial: usize,
    issue: Option<String>,
}

impl KoreroApp {
    fn camera_signal(&self) -> Option<Room> {
        let (server, _, scope) = self.screen_room()?;
        Some(Room::camera(server.session.clone()?, scope.generation, scope.channel))
    }

    /// Why the camera is unavailable, shown on the disabled Camera button.
    pub(crate) fn camera_blocker(&self) -> Option<&'static str> {
        let Some((_, snapshot, scope)) = self.screen_room() else {
            return Some(t("native.screen.camera.joinVoiceChannelToTurn"));
        };
        if !self.focused_live().is_some_and(|server| server.saved.origin == scope.origin) {
            return Some(t("native.screen.camera.switchToServerYoureIn"));
        }
        if !snapshot.can_use_camera.unwrap_or(snapshot.can_share_screen) {
            return Some(t("native.screen.camera.youDontHavePermissionTo"));
        }
        match snapshot.me() {
            Some(member) if member.admin_muted => Some(t("native.screen.camera.youCantShareVideoWhile")),
            Some(member) if !member.can_receive() => Some(t("native.screen.camera.undeafenAndLeaveAfkTo")),
            Some(_) => None,
            None => Some(t("native.screen.camera.joinVoiceChannelToTurn")),
        }
    }

    /// Keeps the camera state in line with the snapshot: a camera the server no longer lists
    /// stops, and so does watching one.
    pub(super) fn sync_cameras(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.screen_snapshot() else { return };
        let cameras = snapshot.cameras.clone().unwrap_or_default();
        let can_receive = snapshot.me().is_some_and(|member| member.can_receive());
        let blocked = self.camera_blocker().is_some();
        if let Some(share) = &mut self.screen.camera.publishing {
            if let ShareStatus::Live { producer_id, .. } = &share.status {
                let present = cameras.iter().any(|camera| camera.producer_id == *producer_id);
                share.seen |= present;
                if !present && share.seen {
                    self.screen.camera.publishing = None;
                }
            }
        }
        if blocked && self.live.is_some() {
            self.screen.camera.publishing = None;
            if self.modal == Some(Modal::Camera) {
                self.modal = None;
                self.close_camera_setup();
            }
        }
        let watched = self.screen.camera.watching.as_ref().map(|watch| watch.producer_id.clone());
        if watched.is_some_and(|id| !can_receive || !cameras.iter().any(|camera| camera.producer_id == id)) {
            self.screen.camera.watching = None;
            self.refresh_camera_receiver(cx);
        }
    }

    pub(super) fn clear_cameras(&mut self) {
        let camera = &mut self.screen.camera;
        camera.publishing = None;
        camera.watching = None;
        camera.receiver = None;
        camera.issue = None;
        if self.modal == Some(Modal::Camera) {
            self.modal = None;
            self.close_camera_setup();
        }
    }

    pub(super) fn camera_transport_failed(&mut self, transport: &str) {
        let camera = &mut self.screen.camera;
        let receiving = camera.receiver.as_ref().is_some_and(|receiver| receiver.watch.status.borrow().transport_id.as_deref() == Some(transport));
        let sending = camera.publishing.as_ref().is_some_and(|share| matches!(&share.status, ShareStatus::Live { transport_id, .. } if transport_id == transport));
        if receiving {
            camera.receiver = None;
            camera.watching = None;
        }
        if sending {
            camera.publishing = None;
        }
        if receiving || sending {
            camera.issue = Some(t("errors.cameraConnectionFailed").into());
        }
    }

    /// The Camera button: opens the dialog, or turns a shared camera off.
    pub(crate) fn camera_button(&self, cx: &mut Context<Self>) -> Button {
        if self.screen.camera.publishing.is_some() {
            return Button::new("camera-toggle")
                .secondary()
                .icon("video-off")
                .label(t("screen.share.camera"))
                .tooltip(t("screen.share.cameraOff"))
                .on_click(cx.listener(|this, _, _, cx| this.stop_camera(cx)));
        }
        let blocker = self.live.as_ref().and(self.camera_blocker());
        Button::new("camera-toggle")
            .icon("video")
            .label(t("screen.share.camera"))
            .tooltip(blocker.unwrap_or(t("screen.share.cameraOn")))
            .disabled(blocker.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.open_camera_setup(cx)))
    }

    pub(crate) fn open_camera_setup(&mut self, cx: &mut Context<Self>) {
        self.sync_screens(cx);
        if self.live.is_some() && self.camera_blocker().is_some() {
            return;
        }
        self.screen.camera.serial += 1;
        let settings = self.prefs.camera_capture.clone();
        self.form.insert(TextField::CameraBitrate, settings.video_kbps.to_string());
        self.screen.camera.draft = Some(CameraDraft {
            id: self.screen.camera.serial,
            settings,
            cameras: Vec::new(),
            selected: None,
            preview: None,
            opening: None,
            error: None,
        });
        self.open_modal(Modal::Camera, cx);
        self.load_cameras(cx);
    }

    pub(crate) fn close_camera_setup(&mut self) {
        self.screen.camera.draft = None;
        self.form.remove(&TextField::CameraBitrate);
        if self.active_field == Some(TextField::CameraBitrate) {
            self.active_field = None;
        }
    }

    /// Lists cameras, then previews the remembered one (or the first).
    fn load_cameras(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.screen.camera.draft.as_mut() else { return };
        let id = draft.id;
        draft.error = None;
        // `KORERO_GPUI_CAMERA=synthetic` adds a test pattern, like `KORERO_GPUI_AUDIO` for voice.
        let synthetic = std::env::var("KORERO_GPUI_CAMERA").is_ok_and(|value| value == "synthetic");
        let listing = runtime().spawn_blocking(move || {
            let mut cameras = korero_screen::list_cameras()?;
            if synthetic {
                cameras.insert(0, korero_screen::Camera::synthetic());
            }
            Ok::<_, anyhow::Error>(cameras)
        });
        draft.opening = Some(listing.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = listing.await.map_err(anyhow::Error::from).and_then(|result| result);
            let _ = this.update(cx, |app, cx| {
                let Some(draft) = app.screen.camera.draft.as_mut().filter(|draft| draft.id == id) else { return };
                draft.opening = None;
                match result {
                    Ok(cameras) if cameras.is_empty() => draft.error = Some(t("native.screen.camera.noCameraWasFound").into()),
                    Ok(cameras) => {
                        let remembered = draft.settings.device.as_ref().and_then(|device| cameras.iter().position(|camera| camera.id() == *device));
                        draft.cameras = cameras;
                        app.preview_camera(remembered.unwrap_or(0), cx);
                    }
                    Err(error) => draft.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn preview_camera(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(draft) = self.screen.camera.draft.as_mut() else { return };
        let Some(camera) = draft.cameras.get(index).cloned() else { return };
        if let Some(opening) = draft.opening.take() {
            opening.abort();
        }
        let id = draft.id;
        draft.selected = Some(index);
        draft.settings.device = Some(camera.id());
        // Close the old preview first: many cameras can't be opened twice.
        draft.preview = None;
        draft.error = None;
        let (video, frames) = Video::new(cx);
        let opening = runtime().spawn(korero_screen::open_camera(camera, frames));
        draft.opening = Some(opening.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = opening.await.map_err(anyhow::Error::from).and_then(|result| result);
            let _ = this.update(cx, |app, cx| {
                let Some(draft) = app.screen.camera.draft.as_mut().filter(|draft| draft.id == id && draft.selected == Some(index)) else { return };
                draft.opening = None;
                match result {
                    Ok(capture) => {
                        draft.preview = Some(CameraPreview { capture: capture.clone(), video });
                        app.watch_camera_errors(&capture, id, cx);
                    }
                    Err(error) => draft.error = Some(t_with("native.screen.camera.couldntOpenCamera", &[("error", &format!("{:#}", error))])),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows a camera that fails after opening (unplugged, taken by another app) in the dialog.
    fn watch_camera_errors(&self, capture: &Arc<Capture>, id: usize, cx: &mut Context<Self>) {
        let mut errors = capture.errors();
        let source = Arc::downgrade(capture);
        cx.spawn(async move |this, cx| {
            let error = errors.wait_for(Option::is_some).await.ok().and_then(|error| error.clone());
            let Some(error) = error else { return };
            let _ = this.update(cx, |app, cx| {
                if let Some(draft) = app.screen.camera.draft.as_mut().filter(|draft| {
                    draft.id == id && draft.preview.as_ref().is_some_and(|preview| Arc::downgrade(&preview.capture).ptr_eq(&source))
                }) {
                    draft.preview = None;
                    draft.error = Some(error);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn start_camera(&mut self, cx: &mut Context<Self>) {
        if self.camera_blocker().is_some() {
            return;
        }
        let Some(room) = self.camera_signal() else { return };
        let bitrate = self.form.get(&TextField::CameraBitrate).and_then(|text| text.trim().parse::<u32>().ok());
        let codec = match self.prefs.screen_codec {
            prefs::Codec::Auto => None,
            prefs::Codec::H264 => Some(korero_screen::Codec::H264),
            prefs::Codec::Vp8 => Some(korero_screen::Codec::Vp8),
        };
        let Some(draft) = self.screen.camera.draft.as_mut() else { return };
        if draft.opening.is_some() || draft.preview.is_none() {
            return;
        }
        let Some(bitrate) = bitrate.filter(|bitrate| BITRATE_KBPS.contains(bitrate)) else {
            draft.error = Some(t_with("native.screen.camera.enterVideoBitrateBetweenAnd", &[("value", &BITRATE_KBPS.start()), ("value2", &BITRATE_KBPS.end())]));
            cx.notify();
            return;
        };
        draft.settings.video_kbps = bitrate;
        let settings = draft.settings.clone();
        let options = Options { height: Some(settings.height), fps: settings.fps, bitrate: bitrate * 1000, codec, audio: None };
        let preview = draft.preview.as_ref().expect("checked above");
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
        let preview = draft.preview.take().expect("checked above");
        let mut statuses = publication.status.clone();
        let capture = Arc::downgrade(&preview.capture);
        let updates = cx.spawn(async move |this, cx| loop {
            let status = statuses.borrow_and_update().clone();
            let alive = this.update(cx, |app, cx| {
                // Only this publication's updates apply; a newer camera replaces it.
                let Some(share) = app.screen.camera.publishing.as_mut().filter(|share| Arc::downgrade(&share.preview.capture).ptr_eq(&capture)) else { return };
                if let ShareStatus::Ended(error) = status {
                    app.screen.camera.publishing = None;
                    app.screen.camera.issue = Some(error);
                } else {
                    share.status = status;
                }
                cx.notify();
            });
            if alive.is_err() || statuses.changed().await.is_err() {
                break;
            }
        });
        self.screen.camera.issue = None;
        self.screen.camera.publishing = Some(CameraShare {
            preview,
            _publication: publication,
            status: ShareStatus::Connecting,
            seen: false,
            _updates: updates,
        });
        self.update_prefs(|prefs| prefs.camera_capture = settings, cx);
        self.close_modal(cx);
    }

    pub(crate) fn stop_camera(&mut self, cx: &mut Context<Self>) {
        self.screen.camera.publishing = None;
        cx.notify();
    }

    /// Watches one other member's camera; the server allows one at a time.
    fn toggle_camera_watch(&mut self, producer_id: String, cx: &mut Context<Self>) {
        let camera = &mut self.screen.camera;
        camera.issue = None;
        if camera.watching.as_ref().is_some_and(|watch| watch.producer_id == producer_id) {
            camera.watching = None;
        } else if self.screen_snapshot().and_then(|snapshot| snapshot.me()).is_some_and(|member| member.can_receive()) {
            let (view, frames) = Video::new(cx);
            self.screen.camera.watching = Some(CameraWatch { producer_id, view, frames });
        }
        self.refresh_camera_receiver(cx);
        cx.notify();
    }

    fn refresh_camera_receiver(&mut self, cx: &mut Context<Self>) {
        let sources: Vec<_> = self.screen.camera.watching.iter().map(|watch| WatchSource {
            producer_id: watch.producer_id.clone(),
            audio_producer_id: None,
            frames: watch.frames.clone(),
            volume: 0,
        }).collect();
        if let Some(receiver) = &self.screen.camera.receiver {
            receiver.watch.set_sources(sources);
            return;
        }
        if sources.is_empty() {
            return;
        }
        let Some(room) = self.camera_signal() else { return };
        let watch: Watch = {
            let _runtime = runtime().enter();
            korero_screen::watch(room, sources)
        };
        self.screen.camera.receive_serial += 1;
        let id = self.screen.camera.receive_serial;
        let mut statuses = watch.status.clone();
        let task = cx.spawn(async move |this, cx| {
            while statuses.changed().await.is_ok() {
                let status = statuses.borrow_and_update().clone();
                let alive = this.update(cx, |app, cx| {
                    let camera = &mut app.screen.camera;
                    if camera.receive_serial != id {
                        return;
                    }
                    let stream_error = camera.watching.as_ref().and_then(|watch| status.stream_errors.get(&watch.producer_id).cloned());
                    if let Some(error) = status.error.or(stream_error) {
                        camera.issue = Some(error);
                        camera.receiver = None;
                        camera.watching = None;
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        self.screen.camera.receiver = Some(Receiver { watch, _updates: task });
    }

    /// The camera strip above the chat: buttons to watch others' cameras, then the watched
    /// camera or your own preview.
    pub(crate) fn camera_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let snapshot = self.screen_snapshot()?;
        let camera = &self.screen.camera;
        let own = snapshot.connection_id.as_str();
        let others: Vec<_> = snapshot.cameras.iter().flatten().filter(|share| share.connection_id != own).collect();
        let own_video = camera.publishing.as_ref().filter(|share| matches!(share.status, ShareStatus::Live { .. })).map(|share| share.preview.video.clone());
        if others.is_empty() && own_video.is_none() && camera.watching.is_none() && camera.issue.is_none() {
            return None;
        }
        let can_receive = snapshot.me().is_some_and(|member| member.can_receive());
        let name = |connection: &str| {
            snapshot.members.iter().find(|member| member.connection_id == connection).map_or(t("screen.share.member"), |member| member.display_name.as_str()).to_owned()
        };
        let buttons = others.iter().map(|share| {
            let watching = camera.watching.as_ref().is_some_and(|watch| watch.producer_id == share.producer_id);
            let producer = share.producer_id.clone();
            let button = Button::new(gpui::SharedString::from(format!("camera-watch-{}", share.producer_id)))
                .small()
                .disabled(!can_receive)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_camera_watch(producer.clone(), cx)));
            if watching {
                button.primary().icon("x").label(t("screenPopout.stopWatching"))
            } else {
                button.icon("video").label(t_with("screen.share.watchCamera", &[("name", &name(&share.connection_id))]))
            }
        });
        let shown = camera.watching.as_ref().map(|watch| watch.view.clone()).or(own_video);
        let opening = camera.watching.is_some() && shown.is_none();
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(space::SM)
                .px(space::LG)
                .py(space::SM)
                .border_b_1()
                .border_color(border())
                .when(!others.is_empty(), |strip| strip.child(div().flex().flex_wrap().gap(space::SM).children(buttons)))
                .when_some(shown, |strip, video| {
                    strip.child(div().w_full().h(px(240.)).rounded(radius_md()).overflow_hidden().bg(gpui::rgb(0x111111)).child(video))
                })
                .when(opening, |strip| strip.child(Hint::new(t("screen.share.openingCamera"))))
                .when_some(camera.issue.clone(), |strip, issue| strip.child(ui::form_error(issue)))
                .into_any_element(),
        )
    }

    /// The camera dialog: a preview, the camera, resolution, frame rate and bitrate.
    pub(crate) fn camera_setup(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(draft) = &self.screen.camera.draft else {
            return div().into_any_element();
        };
        let settings = draft.settings.clone();
        let opening = draft.opening.is_some();
        let preview = draft.preview.as_ref().map(|preview| preview.video.clone());
        let error = draft.error.clone();
        let cameras = (draft.cameras.len() > 1).then(|| {
            Select::new("camera-device", draft.cameras.iter().map(|camera| camera.label.clone()))
                .selected(draft.selected)
                .on_select(cx.listener(|this, index: &usize, _, cx| this.preview_camera(*index, cx)))
        });
        let resolution = Select::new("camera-resolution", HEIGHTS.map(|height| format!("{height}p")))
            .selected(HEIGHTS.iter().position(|height| *height == settings.height))
            .on_select(cx.listener(|this, index: &usize, _, cx| {
                if let Some(draft) = &mut this.screen.camera.draft {
                    draft.settings.height = HEIGHTS[*index];
                }
                cx.notify();
            }));
        let fps = Select::new("camera-fps", FPS.map(|fps| format!("{fps} FPS")))
            .selected(FPS.iter().position(|fps| *fps == settings.fps))
            .on_select(cx.listener(|this, index: &usize, _, cx| {
                if let Some(draft) = &mut this.screen.camera.draft {
                    draft.settings.fps = FPS[*index];
                }
                cx.notify();
            }));
        let ready = preview.is_some() && !opening && self.camera_blocker().is_none();
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .child(match preview {
                Some(video) => div().w_full().aspect_ratio(16. / 9.).max_h(px(250.)).overflow_hidden().bg(gpui::rgb(0x111111)).child(video).into_any_element(),
                None => div()
                    .w_full()
                    .h(px(180.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::rgb(0x111111))
                    .child(ui::hint_text(if opening { t("screen.share.openingCamera") } else { t("native.screen.camera.noPreview") }))
                    .into_any_element(),
            })
            .when_some(cameras, |body, select| body.child(Field::new(t("screen.share.camera"), select)))
            .child(
                div()
                    .flex()
                    .gap(space::MD)
                    .child(div().flex_1().min_w_0().child(Field::new(t("screen.share.resolution"), resolution)))
                    .child(div().flex_1().min_w_0().child(Field::new(t("screen.share.frameRate"), fps)))
                    .child(div().flex_1().min_w_0().child(Field::new(
                        t("screen.share.videoBitrate"),
                        self.form_input(TextField::CameraBitrate, "camera-bitrate", "2000", cx),
                    ))),
            )
            .when_some(error, |body, error| body.child(ui::form_error(error)))
            .child(
                DialogActions::new()
                    .child(Button::new("cancel-camera").label(t("common.cancel")).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(
                        Button::new("start-camera")
                            .primary()
                            .label(t("screen.share.startCamera"))
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| this.start_camera(cx))),
                    ),
            )
            .into_any_element()
    }
}
