//! Offline text-to-speech with Sherpa-ONNX. The interface asks for a voice to be prepared, which downloads its
//! model on first use and loads it on the speech worker; it then sends text and receives raw PCM sentences over a
//! channel as they are generated, and plays them through its own audio output alongside the app's other sounds.

pub mod catalog;
pub mod download;
pub mod engine;
pub mod phonemizer;
mod worker;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::{display, CommandResult};
use worker::Worker;

/// Longest text accepted at once; the interface already trims chat messages well below this.
const MAX_TEXT: usize = 4000;

#[derive(Default)]
pub struct SpeechState {
    worker: Worker,
    /// Only one download or load runs at a time; later callers wait and then find the model ready.
    preparing: tokio::sync::Mutex<()>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    loaded: u64,
    total: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    sample_rate: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spoken {
    /// How many audio chunks were sent, so the interface knows when it has them all.
    chunks: u64,
    /// False when the request was cancelled before all of it was generated.
    complete: bool,
}

/// Where models are kept between launches. iOS may clear its cache folder under storage pressure, which Apple
/// requires for re-downloadable data; elsewhere models live with the app's local data.
fn cache_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf> {
    #[cfg(target_os = "ios")]
    let base = app.path().app_cache_dir();
    #[cfg(not(target_os = "ios"))]
    let base = app.path().app_local_data_dir();
    Ok(base.context("The app data folder is unavailable")?.join("speech-models"))
}


/// Downloads `voice`'s model if needed and loads it, reporting download progress on `progress`.
#[tauri::command]
pub async fn speech_prepare<R: Runtime>(
    app: AppHandle<R>,
    voice: String,
    progress: Channel<Progress>,
    state: State<'_, SpeechState>,
) -> CommandResult<Prepared> {
    let prepare = async {
        let (model, voice) = catalog::voice(&voice).ok_or_else(|| anyhow!("Unknown voice {voice}"))?;
        let _preparing = state.preparing.lock().await;
        let cache = cache_dir(&app)?;
        // Report at most every whole percent so a fast connection doesn't flood the interface.
        let last = AtomicU64::new(u64::MAX);
        let dir = download::ensure_installed(&cache, model, phonemizer::needs_file, |loaded, total| {
            let percent = loaded * 100 / total.max(1);
            if last.swap(percent, Ordering::Relaxed) != percent {
                let _ = progress.send(Progress { loaded, total });
            }
        })
        .await?;
        let sample_rate = state.worker.load(model, dir, voice.accent).await?;
        Ok(Prepared { sample_rate })
    };
    prepare.await.map_err(display)
}

/// Speaks `text` with `voice`, sending each generated sentence on `audio` as little-endian 32-bit float samples.
#[tauri::command]
pub async fn speech_speak(
    id: u64,
    text: String,
    voice: String,
    speed: f32,
    audio: Channel<InvokeResponseBody>,
    state: State<'_, SpeechState>,
) -> CommandResult<Spoken> {
    if text.len() > MAX_TEXT {
        return Err("The text is too long to read aloud".into());
    }
    if !speed.is_finite() {
        return Err("Invalid speaking speed".into());
    }
    let sent = std::sync::Arc::new(AtomicU64::new(0));
    let count = sent.clone();
    let sink = Box::new(move |samples: &[f32]| {
        let bytes = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        count.fetch_add(1, Ordering::SeqCst);
        audio.send(InvokeResponseBody::Raw(bytes)).is_ok()
    });
    let complete = state.worker.speak(id, text, voice, speed, sink).await.map_err(display)?;
    Ok(Spoken { chunks: sent.load(Ordering::SeqCst), complete })
}

/// Cancels request `id` and everything requested before it.
#[tauri::command]
pub fn speech_cancel(id: u64, state: State<'_, SpeechState>) {
    state.worker.cancel(id);
}

/// Unloads the model to free its memory, for when speech is turned off. The download stays cached.
#[tauri::command]
pub fn speech_release(state: State<'_, SpeechState>) {
    state.worker.release();
}
