use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use tokio::sync::{oneshot, watch};

use crate::pipeline::{chain, element, failure, filter, init, queue, sink, Pipeline};
use crate::video::FrameHandler;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;

#[cfg(target_os = "macos")]
pub use native::Surface;

/// Initializes Xlib threading before the application starts its windowing or media threads.
pub fn initialize_capture() {
    #[cfg(target_os = "linux")]
    native::initialize_capture();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Display,
    Window,
    Portal,
}

#[derive(Clone)]
pub struct Source {
    pub label: String,
    pub kind: SourceKind,
    id: native::SourceId,
}

/// On Wayland the compositor supplies the picker. Other platforms enumerate displays and
/// windows for the native Korero dialog.
pub async fn list_sources() -> Result<Vec<Source>> {
    init()?;
    native::list().await
}

pub struct Capture {
    pub(crate) frames: watch::Receiver<Option<gst::Sample>>,
    pub(crate) error: watch::Receiver<Option<String>>,
    pub(crate) source: Source,
    controls: watch::Sender<Controls>,
    _stop: oneshot::Sender<()>,
}

#[derive(Clone, Copy)]
struct Controls {
    preview: bool,
    fps: u32,
}

impl Capture {
    pub fn show_preview(&self, visible: bool) {
        self.controls.send_if_modified(|current| {
            let changed = current.preview != visible;
            current.preview = visible;
            changed
        });
    }

    pub(crate) fn set_fps(&self, fps: u32) {
        self.controls.send_if_modified(|current| {
            let changed = current.fps != fps;
            current.fps = fps;
            changed
        });
    }

    pub fn errors(&self) -> watch::Receiver<Option<String>> {
        self.error.clone()
    }

    pub(crate) async fn audio(&self) -> Result<native::Input> {
        native::audio(&self.source.id).await
    }
}

/// Starts a local preview without publishing. The last handle releases the portal session or
/// native capture stream. Both the encoder and the preview can use the same capture.
pub async fn open_source(source: Source, preview: FrameHandler) -> Result<Arc<Capture>> {
    init()?;
    let pipeline = Pipeline::new();
    let mut bus = pipeline.errors();
    let initial = Controls { preview: true, fps: 15 };
    let (controls, mut changes) = watch::channel(initial);
    let preview_visible = Arc::new(AtomicBool::new(true));
    let input = native::video(&source.id, preview.clone(), preview_visible.clone()).await?;
    let (frames, mut first) = watch::channel(None);
    let latest = sink(move |sample| {
        frames.send_replace(Some(sample));
    });
    // The shared frames feed videoconvert and software encoders. Without this, the app sink
    // accepts PipeWire DMA-BUF or D3D11 textures, which neither can read.
    let memory = filter(&gst::Caps::new_empty_simple("video/x-raw"))?;
    let tee = element("tee")?;
    let queue = queue()?;
    let rate = input.fixed_rate.then(|| filter(&fps_caps(initial.fps))).transpose()?;
    if let Some(rate) = &rate {
        chain(
            pipeline.gst(),
            &[&input.element, &memory, rate, &tee, &queue, latest.upcast_ref()],
        )?;
    } else {
        chain(
            pipeline.gst(),
            &[&input.element, &memory, &tee, &queue, latest.upcast_ref()],
        )?;
    }
    #[cfg(not(target_os = "macos"))]
    let valve = crate::video::branch(pipeline.gst(), &tee, true, preview)?;
    let (errors, error) = watch::channel(None);
    let (stop, mut stopping) = oneshot::channel();
    pipeline.play().await?;
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut stopping => break,
                error = failure(&mut bus) => {
                    errors.send_replace(Some(error.to_string()));
                    break;
                }
                Ok(()) = changes.changed() => {
                    let control = *changes.borrow_and_update();
                    preview_visible.store(control.preview, Ordering::Relaxed);
                    #[cfg(not(target_os = "macos"))]
                    valve.set_property("drop", !control.preview);
                    if let Some(rate) = &rate {
                        let caps = fps_caps(control.fps);
                        if rate.property::<gst::Caps>("caps") != caps {
                            rate.set_property("caps", caps);
                        }
                    }
                }
            }
        }
        pipeline.stop().await;
        drop(input);
    });
    let mut starting_error = error.clone();
    tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(10), first.wait_for(Option::is_some)) => {
            result.context("Timed out waiting for a frame from the selected source")?
                .context("The selected source stopped before returning a frame")?;
        }
        result = starting_error.wait_for(Option::is_some) => {
            bail!("{}", result.ok().and_then(|error| error.clone()).unwrap_or_else(|| "Screen capture stopped".into()));
        }
    }
    Ok(Arc::new(Capture {
        frames: first,
        error,
        source,
        controls,
        _stop: stop,
    }))
}

fn fps_caps(fps: u32) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .any_features()
        .field("framerate", gst::Fraction::new(fps as i32, 1))
        .build()
}
