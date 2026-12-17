use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{ensure, Context, Result};
use gst::prelude::*;
use gst_video::prelude::*;

use crate::pipeline::{element, filter, queue, sink};

pub enum Frame {
    /// Tightly packed BGRA, ready for upload to the renderer.
    Bgra { width: u32, height: u32, bytes: Vec<u8> },
    #[cfg(target_os = "macos")]
    Surface(crate::capture::Surface),
}

pub type FrameHandler = Arc<dyn Fn(Frame) + Send + Sync>;

pub(crate) fn branch(
    bin: &impl IsA<gst::Bin>,
    upstream: &gst::Element,
    preview: bool,
    handler: FrameHandler,
) -> Result<gst::Element> {
    let queue = queue()?;
    let valve = element("valve")?;
    let convert = element("videoconvertscale")?;
    let limits = if preview { (960, 540) } else { (4096, 4096) };
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "BGRA")
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field("width", gst::IntRange::new(1, limits.0))
        .field("height", gst::IntRange::new(1, limits.1))
        .build();
    let filter = filter(&caps)?;
    let sink = sink(move |sample| {
        if let Ok(frame) = bgra(sample) {
            handler(frame);
        }
    });
    if preview {
        // Throttle the preview without a framerate caps constraint on the shared capture.
        let last = Mutex::new(None::<Instant>);
        valve
            .static_pad("src")
            .context("Missing preview output")?
            .add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                let mut last = last.lock().unwrap();
                let now = Instant::now();
                if last.is_some_and(|last| now.duration_since(last) < Duration::from_millis(65)) {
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

fn bgra(sample: gst::Sample) -> Result<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps().context("Missing video caps")?)?;
    let frame =
        gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer().context("Missing video buffer")?, &info)?;
    let stride = usize::try_from(frame.plane_stride()[0])?;
    let row_bytes = info.width() as usize * 4;
    let height = info.height() as usize;
    let source = frame.plane_data(0)?;
    ensure!(
        stride >= row_bytes && source.len() >= stride * height,
        "Invalid BGRA frame"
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
    Ok(Frame::Bgra {
        width: info.width(),
        height: info.height(),
        bytes,
    })
}
