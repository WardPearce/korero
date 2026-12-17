//! The speech worker: one dedicated thread that owns the loaded model and runs jobs in order, so generation never
//! blocks the async runtime, the interface, or the voice and screen-sharing pipelines.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use tokio::sync::oneshot;

use super::catalog::{Accent, Model};
use super::engine::Engine;

/// How long a loaded model may sit unused before its memory is given back. Reloading from disk takes under a
/// second, so a long gaming session doesn't keep a few hundred megabytes held for an occasional announcement.
const IDLE_UNLOAD: Duration = Duration::from_secs(5 * 60);

/// Receives each generated sentence. Returning false stops generation.
pub type Sink = Box<dyn FnMut(&[f32]) -> bool + Send>;

enum Job {
    Load { model: &'static Model, dir: PathBuf, accent: Accent, reply: oneshot::Sender<Result<u32>> },
    Speak { id: u64, text: String, voice: String, speed: f32, sink: Sink, reply: oneshot::Sender<Result<bool>> },
    Release,
}

#[derive(Default)]
pub struct Worker {
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    /// Every request with an id up to this one is cancelled. Ids only grow, so one number cancels everything
    /// queued before a stop without tracking requests one by one.
    cancelled: Arc<AtomicU64>,
}

impl Worker {
    fn send(&self, job: Job) -> Result<()> {
        let mut jobs = self.jobs.lock().unwrap();
        let sender = match jobs.as_ref() {
            Some(sender) => sender.clone(),
            None => {
                let (sender, receiver) = mpsc::channel();
                let cancelled = self.cancelled.clone();
                std::thread::Builder::new()
                    .name("korero-speech".into())
                    .spawn(move || run(receiver, cancelled))?;
                *jobs = Some(sender.clone());
                sender
            }
        };
        if let Err(mpsc::SendError(job)) = sender.send(job) {
            // The thread ended after a panic. Start a fresh one for this and later jobs.
            *jobs = None;
            drop(jobs);
            return self.send(job);
        }
        Ok(())
    }

    /// Loads `model` from `dir`, keeping it loaded until `release`. Resolves to its sample rate.
    pub async fn load(&self, model: &'static Model, dir: PathBuf, accent: Accent) -> Result<u32> {
        let (reply, result) = oneshot::channel();
        self.send(Job::Load { model, dir, accent, reply })?;
        result.await.map_err(|_| anyhow!("The speech worker stopped"))?
    }

    /// Speaks `text`, passing sentences to `sink` as they are generated. Resolves to whether all of it was spoken.
    pub async fn speak(&self, id: u64, text: String, voice: String, speed: f32, sink: Sink) -> Result<bool> {
        let (reply, result) = oneshot::channel();
        self.send(Job::Speak { id, text, voice, speed, sink, reply })?;
        result.await.map_err(|_| anyhow!("The speech worker stopped"))?
    }

    /// Cancels request `id` and every earlier one, between sentences if one is being generated.
    pub fn cancel(&self, id: u64) {
        self.cancelled.fetch_max(id, Ordering::SeqCst);
    }

    /// Frees the loaded model's memory once queued jobs finish.
    pub fn release(&self) {
        let _ = self.send(Job::Release);
    }
}

/// What was last loaded, so a model unloaded while idle can come back for the next request.
struct Source {
    model: &'static Model,
    dir: PathBuf,
    accent: Accent,
}

fn run(jobs: mpsc::Receiver<Job>, cancelled: Arc<AtomicU64>) {
    let mut engine: Option<Engine> = None;
    let mut source: Option<Source> = None;
    loop {
        let job = if engine.is_some() {
            match jobs.recv_timeout(IDLE_UNLOAD) {
                Ok(job) => job,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    engine = None;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match jobs.recv() {
                Ok(job) => job,
                Err(_) => break,
            }
        };
        match job {
            Job::Load { model, dir, accent, reply } => {
                let loaded = match engine.as_ref() {
                    Some(engine) if std::ptr::eq(engine.model(), model) => Ok(engine.sample_rate()),
                    _ => {
                        engine = None;
                        Engine::load(model, &dir, accent).map(|loaded| engine.insert(loaded).sample_rate())
                    }
                };
                source = loaded.is_ok().then_some(Source { model, dir, accent });
                let _ = reply.send(loaded);
            }
            Job::Speak { id, text, voice, speed, mut sink, reply } => {
                if engine.is_none() {
                    if let Some(Source { model, dir, accent }) = &source {
                        engine = Engine::load(model, dir, *accent).ok();
                    }
                }
                let result = if cancelled.load(Ordering::SeqCst) >= id {
                    Ok(false)
                } else if let Some(engine) = engine.as_mut() {
                    let cancelled = cancelled.clone();
                    engine.speak(&text, &voice, speed, move |samples| {
                        cancelled.load(Ordering::SeqCst) < id && sink(samples)
                    })
                } else {
                    Err(anyhow!("The speech model is not loaded"))
                };
                let _ = reply.send(result);
            }
            Job::Release => {
                engine = None;
                source = None;
            }
        }
    }
}
