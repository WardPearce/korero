#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use tokio::sync::{oneshot, watch};

use crate::pipeline::{chain, failure, filter, init, sink, Pipeline};
use crate::surface::{self, Memory};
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
    preview: watch::Sender<bool>,
    device_source: gst::Element,
    _stop: oneshot::Sender<()>,
}

#[derive(Clone, Copy)]
struct Controls {
    fps: u32,
    native_memory: bool,
    height: Option<u32>,
}

impl Capture {
    pub fn show_preview(&self, visible: bool) {
        self.preview.send_if_modified(|current| {
            let changed = *current != visible;
            *current = visible;
            changed
        });
    }

    pub(crate) fn configure_video(&self, fps: u32, height: Option<u32>) {
        self.controls.send_if_modified(|current| {
            let changed = current.fps != fps || current.height != height;
            current.fps = fps;
            current.height = height;
            changed
        });
    }

    pub(crate) fn device_source(&self) -> &gst::Element {
        &self.device_source
    }

    pub(crate) async fn system_frames(&self) -> Result<()> {
        self.controls
            .send_if_modified(|current| std::mem::take(&mut current.native_memory));
        let mut frames = self.frames.clone();
        let _ = tokio::time::timeout(
            Duration::from_secs(3),
            frames.wait_for(|sample| {
                sample
                    .as_ref()
                    .and_then(|sample| sample.caps())
                    .is_some_and(|caps| Memory::of(caps) == Memory::System)
            }),
        )
        .await
        .context("The source could not switch to shared memory")?
        .context("The screen capture ended")?;
        Ok(())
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
    #[cfg(windows)]
    if native::modern_available() {
        match start_source(source.clone(), preview.clone(), true).await {
            Ok(capture) => return Ok(capture),
            Err(error) => log::debug!("Direct3D 12 screen capture unavailable: {error:#}"),
        }
    }
    start_source(source, preview, false).await
}

async fn start_source(source: Source, preview: FrameHandler, _modern: bool) -> Result<Arc<Capture>> {
    let pipeline = Pipeline::new();
    let mut bus = pipeline.errors();
    let initial = Controls {
        fps: 15,
        native_memory: true,
        height: None,
    };
    let (controls, mut changes) = watch::channel(initial);
    let (visibility, visible) = watch::channel(true);
    #[cfg(target_os = "macos")]
    let preview_visible = Arc::new(AtomicBool::new(true));
    #[cfg(target_os = "macos")]
    let input = native::video(&source.id, preview, preview_visible.clone()).await?;
    #[cfg(target_os = "linux")]
    let input = native::video(&source.id).await?;
    #[cfg(windows)]
    let input = native::video(&source.id, _modern).await?;
    let native_source = input.element.clone();
    let portal = source.kind == SourceKind::Portal;
    let memory = filter(&surface::capture_caps(&native_source, portal, initial.native_memory))?;
    let (frames, mut first) = watch::channel(None);
    let latest = sink(move |sample| {
        frames.send_replace(Some(sample));
    });
    let rate = input.fixed_rate.then(|| filter(&fps_caps(initial.fps))).transpose()?;
    if let Some(rate) = &rate {
        chain(pipeline.gst(), &[&native_source, &memory, rate, latest.upcast_ref()])?;
    } else {
        chain(pipeline.gst(), &[&native_source, &memory, latest.upcast_ref()])?;
    }
    let (errors, error) = watch::channel(None);
    let (stop, mut stopping) = oneshot::channel();
    pipeline.play().await?;
    #[cfg(not(target_os = "macos"))]
    let preview = crate::video::preview(first.clone(), visible, native_source.clone(), preview);
    #[cfg(target_os = "macos")]
    let preview = async move {
        let mut visible = visible;
        while visible.changed().await.is_ok() {
            preview_visible.store(*visible.borrow_and_update(), Ordering::Relaxed);
        }
    };
    let preview = tokio::spawn(preview);
    tokio::spawn(async move {
        let mut applied = initial;
        loop {
            tokio::select! {
                _ = &mut stopping => break,
                error = failure(&mut bus) => {
                    errors.send_replace(Some(error.to_string()));
                    break;
                }
                Ok(()) = changes.changed() => {
                    let control = *changes.borrow_and_update();
                    if applied.native_memory != control.native_memory {
                        // Renegotiate on the existing PipeWire node or Direct3D source.
                        memory.set_property("caps", surface::capture_caps(&input.element, portal, control.native_memory));
                    }
                    if applied.fps != control.fps {
                        if let Some(rate) = &rate {
                            rate.set_property("caps", fps_caps(control.fps));
                        }
                    }
                    #[cfg(target_os = "macos")]
                    if applied.fps != control.fps || applied.height != control.height {
                        if let Err(error) = input.configure_video(control.fps, control.height) {
                            log::warn!("Could not update ScreenCaptureKit capture geometry: {error:#}");
                        }
                    }
                    applied = control;
                }
            }
        }
        preview.abort();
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
        preview: visibility,
        device_source: native_source,
        _stop: stop,
    }))
}

fn fps_caps(fps: u32) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .any_features()
        .field("framerate", gst::Fraction::new(fps as i32, 1))
        .build()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// Local capture and preview support.
    pub capture: bool,
    pub system_audio: bool,
    pub excludes_own_audio: bool,
    pub encode: Vec<crate::Codec>,
    pub decode: Vec<crate::Codec>,
}

/// Reports installed media support without opening a capture or triggering a permission prompt.
pub fn capabilities() -> Result<Capabilities> {
    use crate::{pipeline::has, Codec};
    init()?;
    let (capture, system_audio) = native::available();
    let system_audio = system_audio && has("opusenc") && has("rtpopuspay");
    let rtc = crate::rtc::require_plugins().is_ok();
    Ok(Capabilities {
        capture,
        system_audio,
        excludes_own_audio: system_audio && !cfg!(target_os = "linux"),
        encode: Codec::ALL
            .into_iter()
            .filter(|codec| rtc && codec.can_encode())
            .collect(),
        decode: Codec::ALL
            .into_iter()
            .filter(|codec| rtc && codec.can_decode())
            .collect(),
    })
}
