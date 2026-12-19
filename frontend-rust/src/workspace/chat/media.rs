//! Attachment cards and playback controls for channel chat.

use crate::i18n::{t, t_with};
use std::time::Duration;

use gpui::{div, img, prelude::*, px, relative, Animation, AnimationExt, AnyElement, Context, Div, Hsla, Render, SharedString, Transformation, Window};
use korero_client::chat::Message;

use crate::app::KoreroApp;
use crate::components::{Button, IconButton};
#[cfg(feature = "video")]
use crate::state::chat::AttachmentId;
use crate::state::chat::{AttachmentRef, MediaKind, PreviewImage, RoomChat, Viewer};
use crate::theme::{self, *};
use crate::ui;

#[cfg(feature = "video")]
use crate::state::chat::video::{Control, VideoState};

/// Stands in for the player's clock in builds without playback.
#[cfg(not(feature = "video"))]
#[derive(Default)]
struct MediaClock {
    playing: bool,
}

/// A spinning `loader-circle`.
fn spinner(size: f32, color: Hsla) -> AnyElement {
    ui::icon("loader-circle", size, color)
        .with_animation("spinner", Animation::new(Duration::from_millis(900)).repeat(), |icon, delta| {
            icon.with_transformation(Transformation::rotate(gpui::percentage(delta)))
        })
        .into_any_element()
}

#[cfg(feature = "video")]
fn fraction(position: Duration, duration: Option<Duration>) -> f32 {
    duration.filter(|duration| !duration.is_zero())
        .map_or(0., |duration| (position.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.) as f32)
}

/// The inline video's box (`.chat-video`: `min(100%, 28rem)`, 16:9).
const VIDEO_WIDTH: f32 = 448.;
const VIDEO_HEIGHT: f32 = 252.;

impl KoreroApp {
    /// A channel message's files.
    pub(super) fn render_chat_attachments(&mut self, message: &Message, cx: &mut Context<Self>) -> Div {
        let files = message.attachments.iter().cloned().enumerate()
            .map(|(index, info)| AttachmentRef::new(message.id.clone(), index, info)).collect();
        self.render_attachments(files, cx)
    }

    /// A message's files, as `MessageAttachments.svelte` lays them out: image and video previews,
    /// then a player for each audio file, then a download button for every file.
    pub(super) fn render_attachments(&mut self, files: Vec<AttachmentRef>, cx: &mut Context<Self>) -> Div {
        // Several images show as one gallery; videos keep their own players.
        let images: Vec<_> = files.iter().filter(|file| file.kind() == MediaKind::Image).cloned().collect();
        let gallery = images.len() > 1;
        let mut media: Vec<_> = Vec::new();
        if gallery {
            media.push(self.image_gallery(&images, cx));
        }
        media.extend(files.iter()
            .filter(|file| file.kind() == MediaKind::Video || (!gallery && file.kind() == MediaKind::Image))
            .map(|file| self.media_embed(file, cx)).collect::<Vec<_>>());
        let audio: Vec<_> = files.iter().filter(|file| file.kind() == MediaKind::Audio)
            .map(|file| self.audio_player(file, cx)).collect();
        div().flex().flex_col().items_start().gap(space::XS).min_w_0().max_w_full()
            .when(!media.is_empty(), |body| body.child(div().flex().flex_wrap().gap(space::XS).max_w_full().children(media)))
            .children(audio)
            .child(div().flex().flex_wrap().gap(px(6.)).max_w_full().children(files.into_iter().map(|file| {
                let label = file.info.name.clone();
                let size = file_size(file.info.size);
                Button::new(SharedString::from(format!("save-attachment-{}-{}", file.id.message_id, file.id.index)))
                    .icon("download").max_w_full().tooltip(t_with("native.chat.media.download", &[("size", &size)]))
                    .child(div().min_w_0().truncate().child(label))
                    .on_click(cx.listener(move |app, _, _, cx| app.save_chat_attachment(file.clone(), cx)))
            })))
    }

    fn media_embed(&mut self, file: &AttachmentRef, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("{}-{}", file.id.message_id, file.id.index);
        if file.kind() == MediaKind::Video {
            return self.video_embed(file, &key, cx);
        }
        let open = file.clone();
        if !self.checks.contains("chat.preview") {
            return Button::new(SharedString::from(format!("show-image-{key}"))).small().ghost().icon("image").label(t("chat.embed.showImage"))
                .on_click(cx.listener(move |app, _, _, cx| app.open_chat_viewer(open.clone(), cx)))
                .into_any_element();
        }
        let preview = self.attachment_preview(file, cx);
        div().id(SharedString::from(format!("image-embed-{key}"))).flex().items_center().justify_center()
            .w(px(320.)).max_w_full().h(px(200.)).rounded(radius_md()).overflow_hidden().bg(theme::muted()).cursor_pointer()
            .tooltip(crate::components::Tooltip::text(file.info.name.clone()))
            .child(match preview {
                Some(PreviewImage::Ready(image)) => img(image).size_full().into_any_element(),
                Some(PreviewImage::Loading) => ui::hint_text(t("native.chat.media.loadingImage")).into_any_element(),
                _ => div().flex().flex_col().items_center().gap(space::XS).child(ui::icon("image", 28., muted_foreground()))
                    .child(ui::hint_text(t("native.chat.media.openImage"))).into_any_element(),
            })
            .on_click(cx.listener(move |app, _, _, cx| app.open_chat_viewer(open.clone(), cx)))
            .into_any_element()
    }

    /// `VideoPlayer.svelte`: a black 16:9 box with a play button, playing in place once pressed.
    fn video_embed(&mut self, file: &AttachmentRef, key: &str, cx: &mut Context<Self>) -> AnyElement {
        let play = file.clone();
        let frame = div().id(SharedString::from(format!("video-embed-{key}"))).relative().flex().items_center().justify_center()
            .w(px(VIDEO_WIDTH)).max_w_full().h(px(VIDEO_HEIGHT)).rounded(radius_md()).overflow_hidden().bg(theme::black(1.));
        let play_button = || div().flex().items_center().justify_center().size(px(54.)).rounded_full().bg(primary())
            .child(ui::icon("play", 22., primary_foreground()));
        if !cfg!(feature = "video") {
            return frame.child(ui::hint_text(t("native.chat.media.downloadVideoToPlayIt"))).into_any_element();
        }
        let Some(viewer) = self.inline_media(&file.id, cx) else {
            return frame.cursor_pointer().tooltip(crate::components::Tooltip::text(t_with("chat.embed.playVideo", &[("name", &file.info.name)])))
                .child(play_button())
                .on_click(cx.listener(move |app, _, _, cx| app.play_chat_media(play.clone(), cx)))
                .into_any_element();
        };
        let light = |text: String| div().px(space::LG).text_center().text_size(text_small()).text_color(gpui::white().opacity(0.8)).child(text);
        if viewer.loading {
            return frame.child(light(t("native.chat.media.loadingVideo").into())).into_any_element();
        }
        #[cfg(feature = "video")]
        {
            let video = viewer.video.clone();
            if let Some(error) = viewer.error.clone().or(video.error.clone()) {
                return frame.child(light(error)).into_any_element();
            }
            let id = file.id.clone();
            let controls = self.media_controls(&id, &video, true, cx);
            return frame.cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| app.play_chat_media(play.clone(), cx)))
                .when_some(video.frame.clone(), |frame, image| frame.child(img(image).size_full()))
                .when(!video.playing, |frame| frame.child(div().absolute().inset_0().flex().items_center().justify_center().child(play_button())))
                .child(div().absolute().left_0().right_0().bottom_0().child(controls))
                .into_any_element();
        }
        #[allow(unreachable_code)]
        frame.into_any_element()
    }

    /// `AudioAttachment.svelte`: a rounded bar with play, a seek track and the time.
    fn audio_player(&mut self, file: &AttachmentRef, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("{}-{}", file.id.message_id, file.id.index);
        let viewer = self.inline_media(&file.id, cx);
        let loading = viewer.as_ref().is_some_and(|viewer| viewer.loading);
        #[cfg(feature = "video")]
        let (video, failed) = viewer.as_ref().map_or_else(|| (VideoState::default(), false), |viewer| {
            (viewer.video.clone(), viewer.error.is_some() || viewer.video.error.is_some())
        });
        #[cfg(not(feature = "video"))]
        let (video, failed) = (MediaClock::default(), true);
        let playing = !loading && video.playing && !failed;
        let play = file.clone();
        let toggle = div().id(SharedString::from(format!("audio-toggle-{key}"))).flex().flex_none().items_center().justify_center()
            .size(px(32.)).rounded_full().bg(primary())
            .map(|button| if failed { button.opacity(0.5) } else {
                button.cursor_pointer().hover(|style| style.opacity(0.92))
                    .tooltip(crate::components::Tooltip::text(format!("{} {}", if playing { t("native.chat.media.pause") } else { t("native.chat.media.play") }, file.info.name)))
                    .on_click(cx.listener(move |app, _, _, cx| app.play_chat_media(play.clone(), cx)))
            })
            .child(if loading {
                spinner(16., primary_foreground())
            } else {
                ui::icon(if playing { "pause" } else { "play" }, 16., primary_foreground()).into_any_element()
            });
        let body: AnyElement = if failed {
            div().flex_1().text_size(text_caption()).text_color(muted_foreground()).child(t("chat.embed.audioFailed")).into_any_element()
        } else {
            #[cfg(feature = "video")]
            {
                let id = file.id.clone();
                // A finished recording rewinds, as the web player does.
                let position = if video.ended { std::time::Duration::ZERO } else { video.position };
                let time = match video.duration.filter(|duration| !duration.is_zero()) {
                    Some(duration) => format!("{} / {}", media_time(position.as_secs()), media_time(duration.as_secs())),
                    None => media_time(position.as_secs()),
                };
                let fraction = fraction(position, video.duration);
                let seekable = viewer.is_some() && video.duration.is_some_and(|duration| !duration.is_zero());
                div().flex().flex_1().items_center().gap(px(10.)).min_w_0()
                    .child(self.seek_track(SharedString::from(format!("audio-seek-{key}")), fraction, seekable, false, id, cx))
                    .child(div().flex_none().text_size(text_caption()).text_color(muted_foreground()).child(time))
                    .into_any_element()
            }
            #[cfg(not(feature = "video"))]
            div().into_any_element()
        };
        let _ = video;
        div().flex().items_center().gap(px(10.)).w(px(352.)).max_w_full().pl(px(6.)).pr(px(12.)).py(px(6.))
            .rounded_full().bg(theme::muted())
            .child(toggle)
            .child(body)
            .into_any_element()
    }

    /// The inline video's control bar: play, the seek track, the time and mute.
    #[cfg(feature = "video")]
    fn media_controls(&mut self, id: &AttachmentId, video: &VideoState, light: bool, cx: &mut Context<Self>) -> AnyElement {
        let (toggle_id, mute_id) = (id.clone(), id.clone());
        let time = match video.duration.filter(|duration| !duration.is_zero()) {
            Some(duration) => format!("{} / {}", media_time(video.position.as_secs()), media_time(duration.as_secs())),
            None => media_time(video.position.as_secs()),
        };
        let seekable = video.duration.is_some_and(|duration| !duration.is_zero());
        let icon_button = |name: &'static str, label: &'static str, id: &'static str| div().id(id).flex().flex_none().items_center().justify_center()
            .size(px(28.)).rounded(radius_md()).cursor_pointer().hover(|style| style.bg(gpui::white().opacity(0.16)))
            .tooltip(crate::components::Tooltip::text(label))
            .child(ui::icon(name, 16., gpui::white()));
        let key = format!("{}-{}", id.message_id, id.index);
        div().id(SharedString::from(format!("video-controls-{key}"))).flex().items_center().gap(space::SM).px(space::SM).py(space::XS)
            .bg(theme::black(0.55))
            // Clicks on the bar don't reach the video behind it.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(icon_button(if video.playing { "pause" } else { "play" }, if video.playing { t("native.chat.media.pause") } else { t("native.chat.media.play") }, "video-toggle")
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.control_chat_media(&toggle_id, Control::TogglePlayback, cx);
                })))
            .child(self.seek_track(SharedString::from(format!("video-seek-{key}")), fraction(video.position, video.duration), seekable, light, id.clone(), cx))
            .child(div().flex_none().text_size(text_caption()).text_color(gpui::white().opacity(0.85)).child(time))
            .child(icon_button(if video.muted { "volume-x" } else { "volume-2" }, if video.muted { t("native.chat.media.unmute") } else { t("native.chat.media.mute") }, "video-mute")
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.control_chat_media(&mute_id, Control::ToggleMute, cx);
                })))
            .into_any_element()
    }

    /// A thin seek track with a round thumb (`.audio-position`). Pressing it seeks there.
    #[cfg(feature = "video")]
    fn seek_track(&mut self, element_id: SharedString, fraction: f32, seekable: bool, light: bool, id: AttachmentId, cx: &mut Context<Self>) -> AnyElement {
        use gpui::{canvas, Bounds, MouseButton};
        use std::{cell::Cell, rc::Rc};
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measure = bounds.clone();
        let rest = if light { gpui::white().opacity(0.3) } else { foreground().opacity(0.2) };
        div().id(element_id).relative().flex_1().min_w_0().h(px(16.)).flex().items_center()
            .child(div().w_full().h(px(4.)).rounded_full().bg(rest).overflow_hidden()
                .child(div().w(relative(fraction)).h_full().bg(primary())))
            .child(div().absolute().top(px(2.)).left(relative(fraction)).ml(px(-6.)).size(px(12.)).rounded_full().bg(primary()))
            .child(canvas(move |area, _, _| measure.set(area), |_, _, _, _| {}).absolute().size_full())
            .when(seekable, |track| track.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |app, event: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let area: Bounds<gpui::Pixels> = bounds.get();
                if area.size.width > px(0.) {
                    let fraction = ((event.position.x - area.origin.x) / area.size.width).clamp(0., 1.);
                    app.control_chat_media(&id, Control::Seek(f64::from(fraction)), cx);
                }
            })))
            .into_any_element()
    }

    pub(super) fn chat_draft_files(&self, room: &RoomChat, cx: &mut Context<Self>) -> Div {
        let serial = room.serial;
        div().flex().flex_wrap().gap(space::SM).children(room.draft.files.iter().enumerate().map(|(index, file)| {
            div().id(("draft-file", index)).flex().items_center().gap(space::SM).max_w(relative(1.))
                .pl(space::MD).rounded(radius_md()).border_1().border_color(border()).bg(theme::card())
                .child(ui::icon("paperclip", 14., muted_foreground()))
                .child(div().min_w_0().max_w(px(190.)).truncate().text_size(text_small()).child(file.name.clone()))
                .child(div().flex_none().text_size(text_caption()).text_color(muted_foreground()).child(file_size(file.size)))
                .child(IconButton::new("remove-draft-file", "x").ghost().tooltip(t("chat.composer.removeAttachment")).disabled(room.sending)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial && index < room.draft.files.len() && !room.sending) {
                            room.draft.files.remove(index);
                            room.error = None;
                            cx.notify();
                        }
                    })))
        }))
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface_height = (window.viewport_size().height * 0.62).min(px(660.));
        let body = div().flex().flex_col().gap(space::MD)
            .when(self.loading, |body| body.child(ui::hint_text(t("native.chat.media.loadingAttachment"))))
            .when_some(self.error.clone(), |body, error| body.child(ui::form_error(error)))
            .when_some(self.save_error.clone(), |body, error| body.child(ui::form_error(error)))
            .when_some(self.image.clone(), |body, image| body.child(
                div().flex().items_center().justify_center().w_full().h(surface_height)
                    .rounded(radius_md()).bg(theme::field()).overflow_hidden().child(img(image).size_full()),
            ));
        #[cfg(feature = "video")]
        return body.when(self.player.is_some(), |body| body.child(self.playback_controls(surface_height, cx)));
        #[cfg(not(feature = "video"))]
        {
            let _ = cx;
            body
        }
    }
}

#[cfg(feature = "video")]
impl Viewer {
    fn playback_controls(&self, height: gpui::Pixels, cx: &mut Context<Self>) -> Div {
        use gpui::{canvas, Bounds, MouseButton};
        use std::{cell::Cell, rc::Rc};

        let video = &self.video;
        let seeking = video.duration.is_some_and(|duration| !duration.is_zero()) && video.error.is_none();
        let fraction = video.duration.filter(|duration| !duration.is_zero())
            .map_or(0., |duration| (video.position.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.));
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measure = bounds.clone();
        let elapsed = media_time(video.position.as_secs());
        let time = video.duration.map_or(elapsed.clone(), |duration| format!("{elapsed} / {}", media_time(duration.as_secs())));
        let label = if video.ended { t("native.chat.media.replay") } else if video.playing { t("native.chat.media.pause") } else { t("native.chat.media.play") };

        div().flex().flex_col().gap(space::MD)
            .when_some(video.error.clone(), |body, error| body.child(ui::form_error(error)))
            .when_some(video.frame.clone(), |body, frame| body.child(
                div().rounded(radius_md()).w_full().h(height).overflow_hidden()
                    .bg(theme::black(1.)).child(img(frame).size_full()),
            ))
            .when(video.frame.is_none() && video.error.is_none() && self.file.kind() == MediaKind::Video, |body| {
                body.child(div().flex().items_center().justify_center().h(px(160.)).bg(theme::field())
                    .child(ui::hint_text(t("native.chat.media.preparingVideo"))))
            })
            .child(
                div().flex().items_center().gap(space::SM)
                    .child(Button::new("play-pause").small().label(label).disabled(video.error.is_some())
                        .on_click(cx.listener(|viewer, _, _, _| {
                            if let Some(player) = &viewer.player { player.control(Control::TogglePlayback); }
                        })))
                    .child(Button::new("video-mute").small().label(if video.muted { t("native.chat.media.unmute") } else { t("native.chat.media.mute") }).disabled(video.error.is_some())
                        .on_click(cx.listener(|viewer, _, _, _| {
                            if let Some(player) = &viewer.player { player.control(Control::ToggleMute); }
                        })))
                    .child(
                        div().id("video-seek").relative().flex_1().min_w_0().h(px(24.)).flex().items_center()
                            .child(div().w_full().h(px(5.)).rounded_full().bg(border()).overflow_hidden()
                                .child(div().w(relative(fraction as f32)).h_full().bg(primary())))
                            .child(canvas(move |area, _, _| measure.set(area), |_, _, _, _| {}).absolute().size_full())
                            .when(seeking, |bar| bar.cursor_pointer().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |viewer, event: &gpui::MouseDownEvent, _, cx| {
                                    let area: Bounds<gpui::Pixels> = bounds.get();
                                    if let Some(player) = viewer.player.as_ref().filter(|_| area.size.width > px(0.)) {
                                        let fraction = (event.position.x - area.origin.x) / area.size.width;
                                        player.control(Control::Seek(f64::from(fraction)));
                                    }
                                    cx.stop_propagation();
                                }),
                            )),
                    )
                    .child(div().flex_none().text_size(text_small()).text_color(muted_foreground()).child(time)),
            )
    }
}

#[cfg(feature = "video")]
fn media_time(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn file_size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.1} KiB", bytes as f64 / 1024.),
        _ => format!("{:.1} MiB", bytes as f64 / 1_048_576.),
    }
}
