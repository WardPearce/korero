//! Attachment cards and playback controls for channel chat.

use gpui::{div, img, prelude::*, px, relative, Context, Div, FontWeight, Render, Window};
use korero_client::chat::Message;

use crate::app::KoreroApp;
#[cfg(feature = "video")]
use crate::components::Button;
use crate::components::IconButton;
use crate::state::chat::{AttachmentRef, MediaKind, PreviewImage, RoomChat, Viewer};
use crate::theme::{self, *};
use crate::ui;

#[cfg(feature = "video")]
use crate::state::chat::video::Control;

impl KoreroApp {
    pub(super) fn render_chat_attachments(&mut self, message: &Message, cx: &mut Context<Self>) -> Div {
        div().flex().flex_wrap().gap(space::SM).children(
            message.attachments.iter().cloned().enumerate().map(|(index, info)| {
                let file = AttachmentRef::new(message.id.clone(), index, info);
                let kind = file.kind();
                let inline = self.checks.contains("chat.preview");
                let preview = inline.then(|| self.attachment_preview(&file, cx)).flatten();
                let open = file.clone();
                let save = file.clone();
                div().id(("attachment-card", index)).flex().flex_col().w(px(276.)).max_w(relative(1.))
                    .rounded(radius_lg()).border_1().border_color(border()).bg(theme::card()).overflow_hidden()
                    .when(kind == MediaKind::Image && inline, |card| {
                        card.child(div().id("attachment-preview").flex().items_center().justify_center().h(px(152.))
                            .overflow_hidden().bg(theme::field()).cursor_pointer()
                            .child(match preview {
                                Some(PreviewImage::Ready(image)) => img(image).size_full().into_any_element(),
                                Some(PreviewImage::Loading) => ui::hint_text("Loading image…").into_any_element(),
                                _ => ui::hint_text("Open image").into_any_element(),
                            })
                            .on_click(cx.listener(move |app, _, _, cx| app.open_chat_viewer(open.clone(), cx))))
                    })
                    .child(
                        div().flex().items_center().min_w_0().gap(space::SM).px(space::SM).py(space::XS)
                            .when(kind != MediaKind::File, |row| {
                                let file = file.clone();
                                let icon = match kind {
                                    MediaKind::Image => "image",
                                    MediaKind::Audio => "volume-2",
                                    _ => "play",
                                };
                                row.child(IconButton::new("open-attachment", icon).ghost()
                                    .tooltip(if kind == MediaKind::Image { "Open image" } else { "Play attachment" })
                                    .on_click(cx.listener(move |app, _, _, cx| app.open_chat_viewer(file.clone(), cx))))
                            })
                            .when(kind == MediaKind::File, |row| row.child(ui::icon("paperclip", 16., muted_foreground())))
                            .child(
                                div().flex_1().min_w_0()
                                    .child(div().truncate().text_size(text_small()).font_weight(FontWeight::MEDIUM).child(file.info.name.clone()))
                                    .child(div().text_size(text_caption()).text_color(muted_foreground()).child(file_size(file.info.size))),
                            )
                            .child(IconButton::new("save-attachment", "download").ghost().tooltip("Download attachment")
                                .on_click(cx.listener(move |app, _, _, cx| app.save_chat_attachment(save.clone(), cx)))),
                    )
            }),
        )
    }

    pub(super) fn chat_draft_files(&self, room: &RoomChat, cx: &mut Context<Self>) -> Div {
        let serial = room.serial;
        div().flex().flex_wrap().gap(space::SM).children(room.draft.files.iter().enumerate().map(|(index, file)| {
            div().id(("draft-file", index)).flex().items_center().gap(space::SM).max_w(relative(1.))
                .pl(space::MD).rounded(radius_md()).border_1().border_color(border()).bg(theme::card())
                .child(ui::icon("paperclip", 14., muted_foreground()))
                .child(div().min_w_0().max_w(px(190.)).truncate().text_size(text_small()).child(file.name.clone()))
                .child(div().flex_none().text_size(text_caption()).text_color(muted_foreground()).child(file_size(file.size)))
                .child(IconButton::new("remove-draft-file", "x").ghost().tooltip("Remove attachment").disabled(room.sending)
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
            .when(self.loading, |body| body.child(ui::hint_text("Loading attachment…")))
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
        let label = if video.ended { "Replay" } else if video.playing { "Pause" } else { "Play" };

        div().flex().flex_col().gap(space::MD)
            .when_some(video.error.clone(), |body, error| body.child(ui::form_error(error)))
            .when_some(video.frame.clone(), |body, frame| body.child(
                div().rounded(radius_md()).w_full().h(height).overflow_hidden()
                    .bg(theme::black(1.)).child(img(frame).size_full()),
            ))
            .when(video.frame.is_none() && video.error.is_none() && self.file.kind() == MediaKind::Video, |body| {
                body.child(div().flex().items_center().justify_center().h(px(160.)).bg(theme::field())
                    .child(ui::hint_text("Preparing video…")))
            })
            .child(
                div().flex().items_center().gap(space::SM)
                    .child(Button::new("play-pause").small().label(label).disabled(video.error.is_some())
                        .on_click(cx.listener(|viewer, _, _, _| {
                            if let Some(player) = &viewer.player { player.control(Control::TogglePlayback); }
                        })))
                    .child(Button::new("video-mute").small().label(if video.muted { "Unmute" } else { "Mute" }).disabled(video.error.is_some())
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
