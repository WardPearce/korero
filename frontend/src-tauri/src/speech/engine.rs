//! A loaded Sherpa-ONNX voice model. Generation is synchronous and CPU-bound, so an engine only ever runs on the
//! speech worker thread.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{anyhow, Context, Result};
use sherpa_onnx::{GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig};

use super::catalog::{Accent, Family, Model};
use super::phonemizer;

pub struct Engine {
    tts: OfflineTts,
    model: &'static Model,
    /// The accent whose lexicon is loaded, where the platform reads with a lexicon.
    lexicon: Option<Accent>,
    dir: PathBuf,
}

/// Inference threads. Speech is short and runs beside games and voice calls, so it never takes more than two
/// cores, and only one on machines with few.
fn threads() -> i32 {
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    if cores >= 8 { 2 } else { 1 }
}

fn path(dir: &Path, name: &str) -> Result<String> {
    let path = dir.join(name);
    path.to_str().map(str::to_owned).ok_or_else(|| anyhow!("The speech model path is not valid text"))
}

fn model_config(model: &Model, dir: &Path, lexicon: Option<Accent>) -> Result<OfflineTtsModelConfig> {
    let mut config = OfflineTtsModelConfig { num_threads: threads(), provider: Some("cpu".into()), ..Default::default() };
    match model.family {
        Family::Kokoro => {
            config.kokoro = OfflineTtsKokoroModelConfig {
                model: Some(path(dir, model.network)?),
                voices: Some(path(dir, "voices.bin")?),
                tokens: Some(path(dir, "tokens.txt")?),
                lexicon: lexicon.map(|accent| path(dir, accent.lexicon())).transpose()?,
                ..Default::default()
            };
        }
    }
    Ok(config)
}

impl Engine {
    /// Loads `model` from `dir`. Where the platform reads with a lexicon, `accent` picks which one.
    pub fn load(model: &'static Model, dir: &Path, accent: Accent) -> Result<Self> {
        phonemizer::initialize(dir)?;
        let lexicon = phonemizer::USES_LEXICON.then_some(accent);
        let config = OfflineTtsConfig { model: model_config(model, dir, lexicon)?, ..Default::default() };
        let tts = OfflineTts::create(&config).context("Could not load the speech model")?;
        Ok(Self { tts, model, lexicon, dir: dir.to_path_buf() })
    }

    pub fn model(&self) -> &'static Model {
        self.model
    }

    pub fn sample_rate(&self) -> u32 {
        self.tts.sample_rate().max(0) as u32
    }

    /// Reloads with the lexicon for `accent` if the platform reads with lexicons and a different one is loaded.
    fn use_accent(&mut self, accent: Accent) -> Result<()> {
        if self.lexicon.is_some_and(|loaded| loaded != accent) {
            *self = Self::load(self.model, &self.dir.clone(), accent)?;
        }
        Ok(())
    }

    /// Speaks `text` in `voice` at `speed`, handing each sentence's samples to `chunk` as soon as it is generated.
    /// Stops between sentences once `chunk` returns false. Returns whether every sentence was generated.
    pub fn speak(&mut self, text: &str, voice: &str, speed: f32, chunk: impl FnMut(&[f32]) -> bool + 'static) -> Result<bool> {
        let voice = self.model.voice(voice).ok_or_else(|| anyhow!("Unknown voice {voice}"))?;
        self.use_accent(voice.accent)?;
        let phonemes = phonemizer::phonemize(text, voice.accent.espeak_voice())?;
        if phonemes.as_ref().is_some_and(|sentences| sentences.is_empty()) {
            return Ok(true);
        }
        let config = GenerationConfig {
            sid: voice.speaker,
            speed: speed.clamp(0.5, 2.0),
            phoneme_codepoints: phonemes,
            ..Default::default()
        };
        let mut chunk = chunk;
        let stopped = Rc::new(Cell::new(false));
        let flag = stopped.clone();
        let audio = self.tts.generate_with_config(text, &config, Some(move |samples: &[f32], _progress: f32| {
            let keep_going = samples.is_empty() || chunk(samples);
            flag.set(!keep_going);
            keep_going
        }));
        if stopped.get() {
            return Ok(false);
        }
        audio.context("Could not generate speech")?;
        Ok(true)
    }
}
