//! Speaks a line with the app's speech engine and writes it to a mono 16-bit WAV file. Used by
//! `scripts/generate-speech-clips.mjs` to record the built-in spoken sounds, and handy for trying voices.
//!
//!   cargo run --release --example speech_clip -- <voice> <speed> <out.wav> <text>
//!
//! The model is downloaded on first use into `$KORERO_SPEECH_CACHE`, or `target/speech-models` by default.

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use korero_app::speech::{catalog, download, engine::Engine, phonemizer};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [voice, speed, out, text @ ..] = args.as_slice() else {
        bail!("usage: speech_clip <voice> <speed> <out.wav> <text>");
    };
    let speed: f32 = speed.parse().context("speed must be a number")?;
    let (model, _) = catalog::voice(voice).context("unknown voice")?;
    let cache = std::env::var_os("KORERO_SPEECH_CACHE").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/speech-models"));

    let dir = tauri::async_runtime::block_on(download::ensure_installed(&cache, model, phonemizer::needs_file, |loaded, total| {
        eprint!("\rdownloading {}%", loaded * 100 / total.max(1));
    }))?;
    eprintln!();

    let started = Instant::now();
    let accent = model.voice(voice).unwrap().accent;
    let mut engine = Engine::load(model, &dir, accent)?;
    eprintln!("loaded in {:.2?}", started.elapsed());

    let samples = Rc::new(RefCell::new(Vec::new()));
    let collected = samples.clone();
    let started = Instant::now();
    let mut first = None;
    engine.speak(&text.join(" "), voice, speed, move |chunk| {
        first.get_or_insert_with(|| eprintln!("first sentence after {:.2?}", started.elapsed()));
        collected.borrow_mut().extend_from_slice(chunk);
        true
    })?;
    let samples = samples.take();
    let rate = engine.sample_rate();
    eprintln!("{:.2}s of audio in {:.2?}", samples.len() as f32 / rate as f32, started.elapsed());
    write_wav(out, &samples, rate)
}

fn write_wav(path: &str, samples: &[f32], rate: u32) -> Result<()> {
    let mut file = BufWriter::new(File::create(path)?);
    let data = (samples.len() * 2) as u32;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + data).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?; // PCM
    file.write_all(&1u16.to_le_bytes())?; // mono
    file.write_all(&rate.to_le_bytes())?;
    file.write_all(&(rate * 2).to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data.to_le_bytes())?;
    for sample in samples {
        file.write_all(&((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes())?;
    }
    file.flush()?;
    Ok(())
}
