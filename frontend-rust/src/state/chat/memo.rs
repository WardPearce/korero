//! Records a voice memo from the default microphone as Ogg Opus at 32 kbit/s, the format and
//! bitrate the web client records (`voice-memo.ts`).

use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Context as _, Result};
use gst::prelude::*;
use gst_app::{AppSink, AppSinkCallbacks};

use super::compose::memo::BITS_PER_SECOND;

/// A memo being recorded. Dropping it stops the microphone and discards the audio.
pub struct Recording {
    pipeline: gst::Pipeline,
    data: Arc<Mutex<Vec<u8>>>,
}

impl Recording {
    pub fn start() -> Result<Self> {
        gst::init().context("GStreamer couldn’t start.")?;
        let make = |name: &str| gst::ElementFactory::make(name).build()
            .with_context(|| format!("GStreamer’s {name} plug-in is missing."));
        let source = make("autoaudiosrc")?;
        let convert = make("audioconvert")?;
        let resample = make("audioresample")?;
        let caps = gst::ElementFactory::make("capsfilter")
            .property("caps", gst::Caps::builder("audio/x-raw").field("channels", 1i32).field("rate", 48_000i32).build())
            .build()?;
        let encoder = gst::ElementFactory::make("opusenc").property("bitrate", BITS_PER_SECOND as i32).build()
            .context("GStreamer’s Opus encoder is missing.")?;
        let muxer = make("oggmux")?;
        let data = Arc::new(Mutex::new(Vec::new()));
        let collected = data.clone();
        let sink = AppSink::builder().sync(false).build();
        sink.set_callbacks(AppSinkCallbacks::builder().new_sample(move |sink| {
            let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
            if let Some(buffer) = sample.buffer() {
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                collected.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).extend_from_slice(map.as_slice());
            }
            Ok(gst::FlowSuccess::Ok)
        }).build());
        let pipeline = gst::Pipeline::new();
        let elements = [&source, &convert, &resample, &caps, &encoder, &muxer, sink.upcast_ref()];
        pipeline.add_many(elements)?;
        gst::Element::link_many(elements)?;
        pipeline.set_state(gst::State::Playing).context("The microphone couldn’t be opened.")?;
        Ok(Self { pipeline, data })
    }

    /// Stops recording and returns the finished file. Blocks until the encoder has flushed.
    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.pipeline.send_event(gst::event::Eos::new());
        let bus = self.pipeline.bus().ok_or("The recording couldn’t be finished.")?;
        let outcome = loop {
            let Some(message) = bus.timed_pop(gst::ClockTime::from_seconds(5)) else {
                break Err(anyhow!("The recording took too long to finish."));
            };
            match message.view() {
                gst::MessageView::Eos(_) => break Ok(()),
                gst::MessageView::Error(error) => break Err(anyhow!("{}", error.error().message())),
                _ => {}
            }
        };
        let _ = self.pipeline.set_state(gst::State::Null);
        outcome.map_err(|error| error.to_string())?;
        let data = std::mem::take(&mut *self.data.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        if data.is_empty() {
            return Err("The microphone recorded nothing.".into());
        }
        Ok(data)
    }

    pub fn cancel(self) {}
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
