use std::sync::Arc;

use gpui::{img, prelude::*, AnyElement, Context, Entity, ObjectFit, Render, RenderImage, Subscription, Task, Window};
use korero_screen::{Frame, FrameHandler};
use tokio::sync::watch;

#[derive(Clone)]
enum DisplayFrame {
    Image(Arc<RenderImage>),
    #[cfg(target_os = "macos")]
    Surface(korero_screen::Surface),
}

/// Each tile updates its own view. One completed frame per stream can wait for GPUI.
pub(super) struct Video {
    frame: Option<DisplayFrame>,
    _frames: Task<()>,
    _release: Subscription,
}

impl Video {
    pub fn new(window: &Window, cx: &mut gpui::App) -> (Entity<Self>, FrameHandler) {
        let (sender, mut frames) = watch::channel(None);
        let view = cx.new(|cx: &mut Context<Self>| {
            let task = cx.spawn_in(window, async move |view, cx| {
                while frames.changed().await.is_ok() {
                    let frame = frames.borrow_and_update().clone();
                    if view
                        .update_in(cx, |video, window, cx| {
                            if let Some(DisplayFrame::Image(image)) = video.frame.take() {
                                cx.drop_image(image, Some(window));
                            }
                            video.frame = frame;
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
            let release = cx.on_release(|video: &mut Self, cx| {
                if let Some(DisplayFrame::Image(image)) = video.frame.take() {
                    cx.drop_image(image, None);
                }
            });
            Self {
                frame: None,
                _frames: task,
                _release: release,
            }
        });
        let handler = Arc::new(move |frame| {
            let frame = match frame {
                Frame::Bgra { width, height, bytes } => {
                    let Some(pixels) = image::RgbaImage::from_raw(width, height, bytes) else {
                        return;
                    };
                    DisplayFrame::Image(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
                }
                #[cfg(target_os = "macos")]
                Frame::Surface(surface) => DisplayFrame::Surface(surface),
            };
            sender.send_replace(Some(frame));
        });
        (view, handler)
    }
}

impl Render for Video {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        match self.frame.clone() {
            Some(DisplayFrame::Image(image)) => {
                img(image).object_fit(ObjectFit::Contain).size_full().into_any_element()
            }
            #[cfg(target_os = "macos")]
            Some(DisplayFrame::Surface(surface)) => gpui::surface(surface.pixel_buffer())
                .object_fit(ObjectFit::Contain)
                .size_full()
                .into_any_element(),
            None => waiting(),
        }
    }
}

fn waiting() -> AnyElement {
    gpui::div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(gpui::white())
        .child("Opening stream…")
        .into_any_element()
}
