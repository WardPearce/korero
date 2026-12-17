//! Turns text into the phonemes Kokoro speaks. Where espeak-ng is available, every word gets a pronunciation,
//! including the names and slang that chat is full of. Kokoro's lexicon alone would skip any word it doesn't list.
//! iOS has no espeak-ng build, so there Sherpa-ONNX reads with the lexicon.

use std::path::Path;

use anyhow::Result;

/// Whether this platform reads with Kokoro's lexicon instead of espeak-ng, so the lexicon files must be kept.
pub const USES_LEXICON: bool = cfg!(target_os = "ios");

/// Whether a model file is worth unpacking on this platform: lexicons are only read where espeak-ng is missing.
pub fn needs_file(name: &str) -> bool {
    USES_LEXICON || !name.starts_with("lexicon-")
}

/// Sentences of phoneme code points, or `None` where Sherpa-ONNX should read the text with its lexicon.
pub type Phonemes = Option<Vec<Vec<i32>>>;

#[cfg(not(target_os = "ios"))]
mod espeak {
    use std::ffi::CString;
    use std::path::Path;

    use anyhow::{bail, ensure, Context, Result};
    use piper_phonemize_sys as sys;

    /// Points espeak-ng at the data that ships with the model. Only called on the speech worker thread.
    pub fn initialize(data: &Path) -> Result<()> {
        let path = CString::new(data.to_str().context("The speech data path is not valid text")?)?;
        // SAFETY: `path` is a valid C string for the duration of the call.
        let result = unsafe { sys::PiperPhonemizeInitialize(path.as_ptr()) };
        ensure!(result > 0, "Could not load the speech pronunciation data");
        Ok(())
    }

    pub fn phonemize(text: &str, voice: &str) -> Result<Vec<Vec<i32>>> {
        let text = CString::new(text.replace('\0', " "))?;
        let voice = CString::new(voice)?;
        // SAFETY: both strings outlive the call; the result is freed below.
        let result = unsafe { sys::PiperPhonemizeText(text.as_ptr(), voice.as_ptr()) };
        if result.is_null() {
            bail!("Could not work out how to pronounce the text");
        }
        let mut sentences = Vec::new();
        // SAFETY: `result` is non-null and owned here until it is destroyed.
        unsafe {
            let count = sys::PiperPhonemizeResultGetNumSentences(result).max(0);
            for sentence in 0..count {
                let len = sys::PiperPhonemizeResultGetNumPhonemes(result, sentence);
                let phonemes = sys::PiperPhonemizeResultGetPhonemes(result, sentence);
                if len > 0 && !phonemes.is_null() {
                    sentences.push(std::slice::from_raw_parts(phonemes, len as usize).to_vec());
                }
            }
            sys::PiperPhonemizeDestroyResult(result.cast_mut());
        }
        Ok(sentences)
    }
}

/// Prepares the phonemizer for the model in `model_dir`.
pub fn initialize(model_dir: &Path) -> Result<()> {
    #[cfg(not(target_os = "ios"))]
    espeak::initialize(&model_dir.join("espeak-ng-data"))?;
    #[cfg(target_os = "ios")]
    let _ = model_dir;
    Ok(())
}

/// Phonemizes `text` in espeak-ng's `voice`, adjusted to Kokoro's phoneme set.
pub fn phonemize(text: &str, voice: &str) -> Result<Phonemes> {
    #[cfg(not(target_os = "ios"))]
    {
        let american = voice == "en-us";
        let sentences = espeak::phonemize(text, voice)?
            .into_iter()
            .map(|sentence| for_kokoro(&sentence, american))
            .filter(|sentence| !sentence.is_empty())
            .collect();
        Ok(Some(sentences))
    }
    #[cfg(target_os = "ios")]
    {
        let _ = (text, voice);
        Ok(None)
    }
}

/// Kokoro was trained on espeak-ng output with a few phonemes swapped for ones in its vocabulary. These are the
/// same fixes kokoro-js makes, so voices sound as they did before.
#[cfg_attr(target_os = "ios", allow(dead_code))]
fn for_kokoro(phonemes: &[i32], american: bool) -> Vec<i32> {
    let text: String = phonemes.iter().filter_map(|&code| char::from_u32(code as u32)).collect();
    let mut text = text
        .replace("kəkˈoːɹoʊ", "kˈoʊkəɹoʊ")
        .replace("kəkˈɔːɹəʊ", "kˈəʊkəɹəʊ")
        .replace('ʲ', "j")
        .replace('r', "ɹ")
        .replace('x', "k")
        .replace('ɬ', "l");
    if american {
        // "ninety" is said with a flapped t.
        text = text.replace("nˈaɪnti", "nˈaɪndi").replace("nˈaɪndiː", "nˈaɪntiː");
    }
    text.trim().chars().map(|c| c as i32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> Vec<i32> {
        text.chars().map(|c| c as i32).collect()
    }

    #[test]
    fn maps_espeak_phonemes_to_kokoro() {
        assert_eq!(for_kokoro(&codes("rʲɬx"), false), codes("ɹjlk"));
        assert_eq!(for_kokoro(&codes(" nˈaɪnti "), true), codes("nˈaɪndi"));
        assert_eq!(for_kokoro(&codes("nˈaɪntiːn"), true), codes("nˈaɪntiːn"));
        assert_eq!(for_kokoro(&codes("nˈaɪnti"), false), codes("nˈaɪnti"));
    }
}
