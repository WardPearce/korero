use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use anyhow::{anyhow, Context, Result};
use futures::StreamExt;
use gst::prelude::*;
use gst_app::{AppLeakyType, AppSink, AppSrc};

pub(crate) fn init() -> Result<()> {
    gst::init().context("Initializing GStreamer")
}

pub(crate) fn element(name: &str) -> Result<gst::Element> {
    gst::ElementFactory::make(name)
        .build()
        .with_context(|| format!("GStreamer plugin element {name} is unavailable"))
}

pub(crate) fn has(name: &str) -> bool {
    gst::ElementFactory::find(name).is_some()
}

pub(crate) fn queue() -> Result<gst::Element> {
    Ok(gst::ElementFactory::make("queue")
        .property_from_str("leaky", "downstream")
        .property("max-size-buffers", 2_u32)
        .property("max-size-bytes", 0_u32)
        .property("max-size-time", 0_u64)
        .build()?)
}

pub(crate) fn filter(caps: &gst::Caps) -> Result<gst::Element> {
    Ok(gst::ElementFactory::make("capsfilter").property("caps", caps).build()?)
}

pub(crate) fn source() -> AppSrc {
    AppSrc::builder()
        .is_live(true)
        .format(gst::Format::Time)
        .do_timestamp(true)
        .max_buffers(2)
        .max_bytes(0)
        .leaky_type(AppLeakyType::Downstream)
        .build()
}

pub(crate) fn sink(callback: impl Fn(gst::Sample) + Send + Sync + 'static) -> AppSink {
    let sink = AppSink::builder()
        .sync(false)
        .async_(false)
        .enable_last_sample(false)
        .wait_on_eos(false)
        .max_buffers(1)
        .drop(true)
        .build();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                callback(sink.pull_sample().map_err(|_| gst::FlowError::Eos)?);
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    sink
}

pub(crate) fn chain(bin: &impl IsA<gst::Bin>, elements: &[&gst::Element]) -> Result<()> {
    bin.add_many(elements.iter().copied())?;
    gst::Element::link_many(elements.iter().copied())?;
    Ok(())
}

/// Owns the state transition to NULL even on errors, task cancellation, or a dropped UI handle.
pub(crate) struct Pipeline {
    inner: Option<gst::Pipeline>,
    runtime: tokio::runtime::Handle,
    state: Arc<StateTransition>,
}

#[derive(Default)]
struct StateTransition {
    stopped: AtomicBool,
    lock: Mutex<()>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            inner: Some(gst::Pipeline::new()),
            runtime: tokio::runtime::Handle::current(),
            state: Arc::new(StateTransition::default()),
        }
    }

    pub fn gst(&self) -> &gst::Pipeline {
        self.inner.as_ref().expect("live pipeline")
    }

    pub async fn play(&self) -> Result<()> {
        let pipeline = self.gst().clone();
        let state = self.state.clone();
        self.runtime
            .spawn_blocking(move || {
                let _lock = state.lock.lock().unwrap();
                anyhow::ensure!(!state.stopped.load(Ordering::Acquire), "Media setup was cancelled");
                pipeline
                    .set_state(gst::State::Playing)
                    .context("Starting the GStreamer pipeline")?;
                Ok(())
            })
            .await?
    }

    pub fn errors(&self) -> impl futures::Stream<Item = gst::Message> + Unpin + Send + 'static {
        use gst::MessageType::{Eos, Error};
        self.gst().bus().expect("pipeline bus").stream_filtered(&[Error, Eos])
    }

    pub async fn stop(mut self) {
        if let Some(cleanup) = self.cleanup() {
            let _ = cleanup.await;
        }
    }

    fn cleanup(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        let pipeline = self.inner.take()?;
        let state = self.state.clone();
        state.stopped.store(true, Ordering::Release);
        Some(self.runtime.spawn_blocking(move || {
            // A cancelled play() still owns its blocking call, so serialize the last transition.
            let _lock = state.lock.lock().unwrap();
            let _ = pipeline.set_state(gst::State::Null);
        }))
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        drop(self.cleanup());
    }
}

pub(crate) async fn failure(bus: &mut (impl futures::Stream<Item = gst::Message> + Unpin)) -> anyhow::Error {
    match bus.next().await.as_deref().map(gst::MessageRef::view) {
        Some(gst::MessageView::Error(message)) => {
            let element = message.src().map(|src| src.name()).unwrap_or_default();
            anyhow!("{element}: {}", message.error())
        }
        Some(gst::MessageView::Eos(_)) => anyhow!("The media source ended"),
        _ => anyhow!("The GStreamer pipeline closed"),
    }
}
