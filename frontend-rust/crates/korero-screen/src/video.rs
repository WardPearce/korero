use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use gst::prelude::*;
use gst_video::prelude::*;
#[cfg(not(target_os = "macos"))]
use tokio::sync::watch;

use crate::pipeline::{chain, element, filter, queue, sink};
#[cfg(not(target_os = "macos"))]
use crate::{
    pipeline::{failure, feed_video, share_context, source, Pipeline},
    surface::{self, Geometry},
};

pub enum Frame {
    /// Tightly packed BGRA, ready for upload to the renderer.
    Bgra { width: u32, height: u32, bytes: Vec<u8> },
    #[cfg(target_os = "macos")]
    Surface(crate::capture::Surface),
}

pub type FrameHandler = Arc<dyn Fn(Frame) + Send + Sync>;

pub(crate) fn branch(bin: &impl IsA<gst::Bin>, upstream: &gst::Element, handler: FrameHandler) -> Result<()> {
    let queue = queue()?;
    let convert = element("videoconvertscale")?;
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "BGRA")
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field("width", gst::IntRange::new(1, 4096))
        .field("height", gst::IntRange::new(1, 4096))
        .build();
    let filter = filter(&caps)?;
    let sink = frame_sink(handler);
    chain(bin, &[&queue, &convert, &filter, sink.upcast_ref()])?;
    upstream.link(&queue)?;
    Ok(())
}

fn frame_sink(handler: FrameHandler) -> gst_app::AppSink {
    sink(move |sample| {
        if let Ok(frame) = bgra(sample) {
            handler(frame);
        }
    })
}

fn bgra(sample: gst::Sample) -> Result<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps().context("Missing video caps")?)?;
    let frame =
        gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer().context("Missing video buffer")?, &info)?;
    let row_bytes = info.width() as usize * 4;
    let height = info.height() as usize;
    let stride = usize::try_from(frame.plane_stride()[0])?;
    let source = frame.plane_data(0)?;
    ensure!(
        stride >= row_bytes && source.len() >= stride * height,
        "Invalid BGRA frame"
    );
    let mut bytes = if stride == row_bytes {
        source[..row_bytes * height].to_vec()
    } else {
        let mut bytes = Vec::with_capacity(row_bytes * height);
        for row in source.chunks_exact(stride).take(height) {
            bytes.extend_from_slice(&row[..row_bytes]);
        }
        bytes
    };
    // Captured desktops and decoded video are opaque. Some sources leave alpha undefined.
    for pixel in bytes.chunks_exact_mut(4) {
        pixel[3] = u8::MAX;
    }
    Ok(Frame::Bgra {
        width: info.width(),
        height: info.height(),
        bytes,
    })
}

/// Download only the latest preview frame, at most 15 times a second while visible.
/// The capture and encoder can keep running while the preview is hidden or being rebuilt.
#[cfg(not(target_os = "macos"))]
pub(crate) async fn preview(
    frames: watch::Receiver<Option<gst::Sample>>,
    mut visible: watch::Receiver<bool>,
    device_source: gst::Element,
    handler: FrameHandler,
) {
    while visible.wait_for(|shown| *shown).await.is_ok() {
        tokio::select! {
            _ = present(frames.clone(), &device_source, &handler) => return,
            _ = visible.wait_for(|shown| !*shown) => {}
        }
    }
}

#[cfg(not(target_os = "macos"))]
async fn present(
    mut frames: watch::Receiver<Option<gst::Sample>>,
    device_source: &gst::Element,
    handler: &FrameHandler,
) -> Result<()> {
    loop {
        let caps = frames
            .wait_for(Option::is_some)
            .await?
            .as_ref()
            .and_then(|sample| sample.caps_owned())
            .context("Missing screen format")?;
        let render = run_preview(frames.clone(), device_source, &caps, handler);
        // The source can renegotiate while the encoder is starting or falling back to system memory.
        let changed = async {
            frames
                .wait_for(|sample| {
                    sample
                        .as_ref()
                        .and_then(|sample| sample.caps())
                        .is_some_and(|new| new != caps.as_ref())
                })
                .await
                .map(drop)
        };
        tokio::pin!(changed);
        tokio::select! {
            result = render => {
                if let Err(error) = result {
                    log::debug!("Screen preview unavailable: {error:#}");
                }
                changed.await?;
            }
            result = &mut changed => { result?; }
        }
    }
}

#[cfg(not(target_os = "macos"))]
async fn run_preview(
    frames: watch::Receiver<Option<gst::Sample>>,
    device_source: &gst::Element,
    caps: &gst::Caps,
    handler: &FrameHandler,
) -> Result<()> {
    let size = Geometry::of(caps)?.fit(960, 540);
    let mut last = None;
    for path in surface::preview_paths(caps) {
        let pipeline = Pipeline::new();
        let mut bus = pipeline.errors();
        let result = async {
            let input = source();
            pipeline.gst().add(&input)?;
            let output = surface::prepare(pipeline.gst(), input.upcast_ref(), &path, caps, size, "BGRA")?;
            let sink = frame_sink(handler.clone());
            pipeline.gst().add(&sink)?;
            output.link(&sink)?;
            share_context(device_source, pipeline.gst());
            pipeline.play().await?;
            tokio::select! {
                result = feed_video(frames.clone(), input, 15, false) => result,
                error = failure(&mut bus) => Err(error),
            }
        }
        .await;
        pipeline.stop().await;
        last = result.err();
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("No preview converter accepts this memory")))
}
