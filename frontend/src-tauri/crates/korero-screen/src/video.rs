use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{ensure, Context, Result};
use gst::prelude::*;
use gst_video::prelude::*;

use crate::pipeline::{element, filter, queue, sink, Pipeline};
use crate::surface::{self, Geometry};

pub enum Frame {
    /// Tightly packed BGRA, ready for upload to the renderer.
    Bgra { width: u32, height: u32, bytes: Vec<u8> },
    Rgba { width: u32, height: u32, bytes: Vec<u8> },
    #[cfg(target_os = "macos")]
    Surface(crate::capture::Surface),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameFormat {
    #[default]
    Bgra,
    Rgba,
}

pub type FrameHandler = Arc<dyn Fn(Frame) + Send + Sync>;

impl FrameFormat {
    fn caps_name(self) -> &'static str {
        match self {
            Self::Bgra => "BGRA",
            Self::Rgba => "RGBA",
        }
    }
}

pub(crate) fn branch(
    bin: &impl IsA<gst::Bin>,
    upstream: &gst::Element,
    preview: bool,
    format: FrameFormat,
    handler: FrameHandler,
) -> Result<gst::Element> {
    let queue = queue()?;
    let valve = element("valve")?;
    let convert = element("videoconvertscale")?;
    let limits = match (preview, format) {
        (true, _) => (960, 540),
        (false, FrameFormat::Rgba) => (2560, 1440),
        (false, FrameFormat::Bgra) => (4096, 4096),
    };
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", format.caps_name())
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field("width", gst::IntRange::new(1, limits.0))
        .field("height", gst::IntRange::new(1, limits.1))
        .build();
    let filter = filter(&caps)?;
    let sink = sink(move |sample| {
        if let Ok(frame) = packed_frame(sample, format) {
            handler(frame);
        }
    });
    let interval = match (preview, format) {
        (true, _) => Some(Duration::from_millis(65)),
        (false, FrameFormat::Rgba) => Some(Duration::from_millis(31)),
        (false, FrameFormat::Bgra) => None,
    };
    if let Some(interval) = interval {
        // Throttle only the presentation branch so it cannot backpressure capture or streaming.
        let last = Mutex::new(None::<Instant>);
        valve
            .static_pad("src")
            .context("Missing preview output")?
            .add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                let mut last = last.lock().unwrap();
                let now = Instant::now();
                if last.is_some_and(|last| now.duration_since(last) < interval) {
                    gst::PadProbeReturn::Drop
                } else {
                    *last = Some(now);
                    gst::PadProbeReturn::Ok
                }
            });
    }
    crate::pipeline::chain(bin, &[&queue, &valve, &convert, &filter, sink.upcast_ref()])?;
    upstream.link(&queue)?;
    Ok(valve)
}

fn packed_frame(sample: gst::Sample, format: FrameFormat) -> Result<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps().context("Missing video caps")?)?;
    let frame =
        gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer().context("Missing video buffer")?, &info)?;
    let stride = usize::try_from(frame.plane_stride()[0])?;
    let row_bytes = info.width() as usize * 4;
    let height = info.height() as usize;
    let source = frame.plane_data(0)?;
    ensure!(
        stride >= row_bytes && source.len() >= stride * height,
        "Invalid packed video frame"
    );
    let mut bytes = if stride == row_bytes {
        source[..row_bytes * height].to_vec()
    } else {
        let mut packed = Vec::with_capacity(row_bytes * height);
        for row in source.chunks_exact(stride).take(height) {
            packed.extend_from_slice(&row[..row_bytes]);
        }
        packed
    };
    // videoconvert copies BGRx padding into alpha, which GPUI would draw as transparent.
    // Shared screens are opaque.
    for pixel in bytes.chunks_exact_mut(4) {
        pixel[3] = u8::MAX;
    }
    let width = info.width();
    let height = info.height();
    Ok(match format {
        FrameFormat::Bgra => Frame::Bgra { width, height, bytes },
        FrameFormat::Rgba => Frame::Rgba { width, height, bytes },
    })
}

/// The preview takes at most one sample per interval from capture. A failed download
/// or a hidden preview never stalls the capture or encoder pipelines.
pub(crate) async fn preview(
    frames: tokio::sync::watch::Receiver<Option<gst::Sample>>,
    mut visible: tokio::sync::watch::Receiver<bool>,
    device_source: gst::Element,
    format: FrameFormat,
    handler: FrameHandler,
) {
    while visible.wait_for(|visible| *visible).await.is_ok() {
        tokio::select! {
            result = run_preview(frames.clone(), &device_source, format, &handler) => {
                if let Err(error) = result { log::debug!("Screen preview unavailable: {error:#}"); }
            }
            _ = visible.wait_for(|visible| !*visible) => {}
        }
        if visible.wait_for(|visible| !*visible).await.is_err() { return; }
    }
}

async fn run_preview(
    mut frames: tokio::sync::watch::Receiver<Option<gst::Sample>>,
    device_source: &gst::Element,
    format: FrameFormat,
    handler: &FrameHandler,
) -> Result<()> {
    let sample = frames.wait_for(Option::is_some).await?.clone().context("No screen frames")?;
    let caps = sample.caps_owned().context("Missing screen format")?;
    let size = Geometry::of(&caps)?.fit(960, 540);
    let mut last = None;
    for path in surface::preview_paths(&caps) {
        let pipeline = Pipeline::new();
        let mut bus = pipeline.errors();
        let handler = handler.clone();
        let result = async {
            let input = crate::pipeline::source();
            pipeline.gst().add(&input)?;
            let output = surface::prepare(pipeline.gst(), input.upcast_ref(), &path, &caps, size, format.caps_name())?;
            let sink = sink(move |sample| {
                if let Ok(frame) = packed_frame(sample, format) { handler(frame); }
            });
            pipeline.gst().add(&sink)?;
            output.link(&sink)?;
            crate::pipeline::share_context(device_source, pipeline.gst());
            pipeline.play().await?;
            tokio::select! {
                result = crate::pipeline::feed_video(frames.clone(), input, 15, false) => result,
                error = crate::pipeline::failure(&mut bus) => Err(error),
            }
        }.await;
        pipeline.stop().await;
        last = result.err();
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("No preview converter accepts this memory")))
}
