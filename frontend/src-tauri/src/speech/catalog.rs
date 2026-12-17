//! The speech models Kōrero can download. Each entry says where its archive lives, how to verify it, which files
//! to keep from it, and which voices it offers. Adding another Sherpa-ONNX model means adding an entry here and,
//! for a new model family, a branch in `engine::model_config`.

/// The architecture a model needs, which decides how Sherpa-ONNX is configured for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Kokoro,
}

/// The espeak-ng language a voice is phonemized with, and the lexicon used where espeak-ng is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    American,
    British,
}

impl Accent {
    pub fn espeak_voice(self) -> &'static str {
        match self {
            Self::American => "en-us",
            // espeak-ng's plain English voice is British; kokoro-js used it for these voices too.
            Self::British => "en",
        }
    }

    pub fn lexicon(self) -> &'static str {
        match self {
            Self::American => "lexicon-us-en.txt",
            Self::British => "lexicon-gb-en.txt",
        }
    }
}

#[derive(Debug)]
pub struct Voice {
    /// The id the interface stores, e.g. `af_heart`.
    pub id: &'static str,
    /// The speaker index in the model's voice table.
    pub speaker: i32,
    pub accent: Accent,
}

#[derive(Debug)]
pub struct Model {
    /// Also the name of its directory in the model cache.
    pub id: &'static str,
    pub family: Family,
    pub url: &'static str,
    /// SHA-256 of the archive, so a tampered or truncated download is never unpacked.
    pub sha256: &'static str,
    pub size: u64,
    /// The directory inside the archive that holds the model.
    pub root: &'static str,
    /// The ONNX network inside `root`.
    pub network: &'static str,
    /// Paths under `root` to keep; a trailing `/` keeps a whole directory. Others are skipped while unpacking.
    pub keep: &'static [&'static str],
    pub voices: &'static [Voice],
}

impl Model {
    pub fn voice(&self, id: &str) -> Option<&'static Voice> {
        self.voices.iter().find(|voice| voice.id == id)
    }
}

const fn kokoro_voice(id: &'static str, speaker: i32, accent: Accent) -> Voice {
    Voice { id, speaker, accent }
}

/// The English voices offered from Kokoro 82M v1.0. Speaker indices follow
/// `scripts/kokoro/v1.0/generate_voices_bin.py` in Sherpa-ONNX.
const KOKORO_VOICES: &[Voice] = &[
    kokoro_voice("af_aoede", 1, Accent::American),
    kokoro_voice("af_bella", 2, Accent::American),
    kokoro_voice("af_heart", 3, Accent::American),
    kokoro_voice("af_kore", 5, Accent::American),
    kokoro_voice("af_nicole", 6, Accent::American),
    kokoro_voice("af_sarah", 9, Accent::American),
    kokoro_voice("am_fenrir", 14, Accent::American),
    kokoro_voice("am_michael", 16, Accent::American),
    kokoro_voice("am_puck", 18, Accent::American),
    kokoro_voice("bf_emma", 21, Accent::British),
    kokoro_voice("bf_isabella", 22, Accent::British),
    kokoro_voice("bm_fable", 25, Accent::British),
    kokoro_voice("bm_george", 26, Accent::British),
];

/// Kokoro 82M v1.0 with FP32 weights. On desktop CPUs it generates about twice as fast as the int8 model, so a
/// phrase costs half the CPU time, at the price of a larger download and about 200 MB more memory while loaded.
pub const KOKORO: Model = Model {
    id: "kokoro-multi-lang-v1_0",
    family: Family::Kokoro,
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2",
    sha256: "60703707bc05ccd48d60e1eb723f38b07d6e474795a0b6a588d7220400e0f7a4",
    size: 349_886_476,
    root: "kokoro-multi-lang-v1_0",
    network: "model.onnx",
    keep: &["model.onnx", "voices.bin", "tokens.txt", "LICENSE", "espeak-ng-data/", "lexicon-us-en.txt", "lexicon-gb-en.txt"],
    voices: KOKORO_VOICES,
};

/// Kokoro 82M v1.0 with int8 weights: a 132 MB download instead of 350 MB, and about 340 MB of memory instead of
/// 540 MB while loaded, which matters more on phones than its slower generation.
pub const KOKORO_INT8: Model = Model {
    id: "kokoro-int8-multi-lang-v1_0",
    family: Family::Kokoro,
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_0.tar.bz2",
    sha256: "72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653",
    size: 132_353_410,
    root: "kokoro-int8-multi-lang-v1_0",
    network: "model.int8.onnx",
    keep: &["model.int8.onnx", "voices.bin", "tokens.txt", "LICENSE", "espeak-ng-data/", "lexicon-us-en.txt", "lexicon-gb-en.txt"],
    voices: KOKORO_VOICES,
};

/// The models this platform downloads, in order of preference. The first one offering a voice is used for it.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub const MODELS: &[&Model] = &[&KOKORO];
#[cfg(any(target_os = "android", target_os = "ios"))]
pub const MODELS: &[&Model] = &[&KOKORO_INT8];

/// The model offering `voice`, and that voice.
pub fn voice(id: &str) -> Option<(&'static Model, &'static Voice)> {
    MODELS.iter().find_map(|model| model.voice(id).map(|voice| (*model, voice)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_keeps_its_network() {
        for model in [&KOKORO, &KOKORO_INT8] {
            assert!(model.keep.contains(&model.network), "{}", model.id);
            assert!(model.voice("af_heart").is_some());
        }
    }
}
