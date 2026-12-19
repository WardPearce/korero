//! Records a voice memo as Ogg Opus at 32 kbit/s, the format and bitrate the web client records
//! (`voice-memo.ts`), from the microphone chosen in Audio settings or else the system default.

use crate::i18n::{t, t_with};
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
    /// Opens `input`, an Audio settings microphone choice (empty for the system default), and
    /// starts recording. Blocks while devices are listed, so call it off the UI thread.
    pub fn start(input: &str) -> Result<Self> {
        gst::init().context(t("native.state.chat.memo.gstreamerCouldntStart"))?;
        let make = |name: &str| gst::ElementFactory::make(name).build()
            .with_context(|| t_with("native.state.chat.memo.gstreamersPlugInIsMissing", &[("name", &name)]));
        let source = match chosen_microphone(input) {
            Some(source) => source,
            None => make("autoaudiosrc")?,
        };
        let convert = make("audioconvert")?;
        let resample = make("audioresample")?;
        let caps = gst::ElementFactory::make("capsfilter")
            .property("caps", gst::Caps::builder("audio/x-raw").field("channels", 1i32).field("rate", 48_000i32).build())
            .build()?;
        let encoder = gst::ElementFactory::make("opusenc").property("bitrate", BITS_PER_SECOND as i32).build()
            .context(t("native.state.chat.memo.gstreamersOpusEncoderIsMissing"))?;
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
        pipeline.set_state(gst::State::Playing).context(t("native.state.chat.memo.microphoneCouldntBeOpened"))?;
        Ok(Self { pipeline, data })
    }

    /// Stops recording and returns the finished file. Blocks until the encoder has flushed.
    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.pipeline.send_event(gst::event::Eos::new());
        let bus = self.pipeline.bus().ok_or(t("native.state.chat.memo.recordingCouldntBeFinished"))?;
        let outcome = loop {
            let Some(message) = bus.timed_pop(gst::ClockTime::from_seconds(5)) else {
                break Err(anyhow!(t("native.state.chat.memo.recordingTookTooLongTo")));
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
            return Err(t("native.state.chat.memo.microphoneRecordedNothing").into());
        }
        Ok(data)
    }

    pub fn cancel(self) {}
}

/// The capture element for the microphone saved as `input`: the device whose name matches, as
/// voice lists them, or whose properties hold it (Windows saves the Core Audio endpoint ID).
/// `None` for the system default, or when the device is gone, as voice does.
fn chosen_microphone(input: &str) -> Option<gst::Element> {
    if input.is_empty() {
        return None;
    }
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Source"), None);
    monitor.start().ok()?;
    let devices = monitor.devices();
    monitor.stop();
    let holds_id = |device: &gst::Device| device.properties().is_some_and(|properties| {
        properties.iter().any(|(_, value)| value.get::<&str>().is_ok_and(|value| value == input))
    });
    let device = devices.iter().find(|device| device.display_name() == input)
        .or_else(|| devices.iter().find(|device| holds_id(device)))?;
    device.create_element(None).ok()
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
