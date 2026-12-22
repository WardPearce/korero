use crate::i18n::t;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{ensure, Context, Result};
use bzip2::read::BzDecoder;
use sha2::{Digest, Sha256};
use sherpa_onnx::{GeneratedAudio, GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig, OfflineTtsModelConfig};

use super::preferences::{SpeechPreferences, MAX_SPEED, MIN_SPEED};

const MODEL: &str = "kokoro-int8-multi-lang-v1_0";
const MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_0.tar.bz2";
const MODEL_BYTES: u64 = 132_353_410;
const MODEL_SHA256: &str = "72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653";
const MODEL_FILES: [&str; 4] = ["model.int8.onnx", "voices.bin", "tokens.txt", "lexicon-zh.txt"];
const PHONEMIZER_DATA: &str = "espeak-ng-data";

// The speaker IDs are from the Sherpa-ONNX Kokoro v1.0 model. Order matches Speech settings.
const VOICES: [(&str, i32, bool); 13] = [
    ("Heart", 3, false),
    ("Bella", 2, false),
    ("Nicole", 6, false),
    ("Sarah", 9, false),
    ("Kore", 5, false),
    ("Aoede", 1, false),
    ("Michael", 16, false),
    ("Fenrir", 14, false),
    ("Puck", 18, false),
    ("Emma", 21, true),
    ("Isabella", 22, true),
    ("George", 26, true),
    ("Fable", 25, true),
];

pub fn voice_labels() -> impl Iterator<Item = String> {
    VOICES.into_iter().map(|(name, _, british)| {
        let accent = if british { t("native.state.notifications.speech.britishEnglish") } else { t("native.state.notifications.speech.americanEnglish") };
        format!("{name} · {accent}")
    })
}

pub fn voice_index(index: usize) -> usize {
    if index < VOICES.len() { index } else { 0 }
}

/// The spoken version of chat text skips fenced code and reads the host of a link.
pub(super) fn message_text(text: &str) -> String {
    use linkify::{LinkFinder, LinkKind};

    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    let mut spoken = String::new();
    for block in text.split("```").step_by(2) {
        let mut end = 0;
        for link in finder.links(block) {
            let Some((scheme, address)) = link.as_str().split_once("://") else { continue };
            if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
                continue;
            }
            let host = address.split(['/', '?', '#']).next().unwrap_or(address);
            let host = host.rsplit('@').next().unwrap_or(host);
            spoken.push_str(&block[end..link.start()]);
            spoken.push_str(t("native.state.notifications.speech.linkTo"));
            spoken.push_str(host.strip_prefix("www.").unwrap_or(host));
            end = link.end();
        }
        spoken.push_str(&block[end..]);
        spoken.push(' ');
    }
    let spoken = spoken.replace(['*', '_', '~', '`', '>', '#', '|'], " ");
    let mut text = String::new();
    for word in spoken.split_whitespace() {
        if text.len() + word.len() > 1200 {
            text.push('…');
            break;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
    }
    text
}

pub struct Model(OfflineTts);

impl Model {
    pub fn load(cache: &Path, cancelled: &AtomicBool, progress: impl FnMut(u8)) -> Result<Self> {
        let dir = cache.join(MODEL);
        if !is_installed(&dir) {
            install(cache, &dir, cancelled, progress).context(t("native.state.notifications.speech.couldntDownloadKokoroModel"))?;
        }
        ensure!(!cancelled.load(Ordering::Relaxed), t("native.state.notifications.speech.speechSetupWasCancelled"));
        Ok(Self(open_engine(&dir)?))
    }

    pub fn generate(
        &self,
        text: &str,
        settings: SpeechPreferences,
        running: impl FnMut(&[f32], f32) -> bool + 'static,
    ) -> Result<GeneratedAudio> {
        let (_, sid, british) = VOICES[voice_index(settings.voice)];
        let accent = if british { "en" } else { "en-us" };
        let config = GenerationConfig {
            sid,
            speed: settings.speed.clamp(MIN_SPEED, MAX_SPEED),
            extra: Some([("lang".to_owned(), accent.into())].into()),
            ..Default::default()
        };
        let text = text.replace('\0', "");
        let audio = self.0.generate_with_config(&text, &config, Some(running)).context(t("native.state.notifications.speech.kokoroCouldntGenerateSpeech"))?;
        ensure!(!audio.samples().is_empty(), t("native.state.notifications.speech.kokoroReturnedNoAudio"));
        Ok(audio)
    }
}

fn open_engine(dir: &Path) -> Result<OfflineTts> {
    let path = |name: &str| Some(dir.join(name).to_string_lossy().into_owned());
    let config = OfflineTtsConfig {
        model: OfflineTtsModelConfig {
            kokoro: OfflineTtsKokoroModelConfig {
                model: path(MODEL_FILES[0]),
                voices: path(MODEL_FILES[1]),
                tokens: path(MODEL_FILES[2]),
                lexicon: path(MODEL_FILES[3]),
                data_dir: path(PHONEMIZER_DATA),
                lang: Some("en-us".into()),
                ..Default::default()
            },
            num_threads: 2,
            ..Default::default()
        },
        max_num_sentences: 1,
        ..Default::default()
    };
    OfflineTts::create(&config).context(t("native.state.notifications.speech.couldntLoadKokoroModel"))
}

fn is_installed(dir: &Path) -> bool {
    dir.join(PHONEMIZER_DATA).join("phondata").is_file() && MODEL_FILES.iter().all(|name| dir.join(name).is_file())
}

fn install(cache: &Path, destination: &Path, cancelled: &AtomicBool, mut progress: impl FnMut(u8)) -> Result<()> {
    fs::create_dir_all(cache)?;
    let staging = tempfile::tempdir_in(cache)?;
    let archive = staging.path().join("model.tar.bz2");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .build();
    ensure!(!cancelled.load(Ordering::Relaxed), t("native.state.notifications.speech.speechSetupWasCancelled"));
    let mut reader = agent.get(MODEL_URL).call()?.into_reader().take(MODEL_BYTES + 1);
    let mut file = File::create(&archive)?;
    let mut hash = Sha256::new();
    let mut downloaded = 0;
    let mut percent = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        ensure!(!cancelled.load(Ordering::Relaxed), t("native.state.notifications.speech.speechSetupWasCancelled"));
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count])?;
        hash.update(&buffer[..count]);
        downloaded += count as u64;
        let next = (downloaded * 100 / MODEL_BYTES) as u8;
        if next != percent {
            percent = next;
            progress(percent);
        }
    }
    ensure!(downloaded == MODEL_BYTES && format!("{:x}", hash.finalize()) == MODEL_SHA256, t("native.state.notifications.speech.modelArchiveFailedVerification"));
    drop(file);

    tar::Archive::new(BzDecoder::new(File::open(archive)?)).unpack(staging.path())?;
    ensure!(!cancelled.load(Ordering::Relaxed), t("native.state.notifications.speech.speechSetupWasCancelled"));
    let unpacked = staging.path().join(MODEL);
    ensure!(is_installed(&unpacked), t("native.state.notifications.speech.modelArchiveIsIncomplete"));
    // Other profiles can start at the same time. A complete installation wins atomically.
    if let Err(error) = fs::rename(unpacked, destination) {
        if !is_installed(destination) {
            return Err(error.into());
        }
    }
    Ok(())
}
