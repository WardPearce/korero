//! Renders notification cues the way `frontend/src/lib/ui-sounds.ts` plays them with Tone.js.

mod effects;
mod voices;

use crate::i18n::{t, t_with};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;

use super::preferences::Sound;
use effects::{Biquad, Compressor};
use voices::Instrument;

pub const SAMPLE_RATE: u32 = 48_000;
/// Rendered cues are interleaved stereo, because the reverb is.
pub const CHANNELS: u16 = 2;
pub const MAX_CUE_LENGTH: usize = 8_000;

#[derive(Deserialize)]
#[serde(untagged)]
enum Pitch {
    Name(String),
    Hz(f32),
}

impl Pitch {
    fn frequency(&self) -> Option<f32> {
        let Self::Name(name) = self else {
            return match self {
                Self::Hz(hz) if (20. ..=20_000.).contains(hz) => Some(*hz),
                _ => None,
            };
        };
        let mut chars = name.chars().peekable();
        let mut semitones = match chars.next()?.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        if let Some(&accidental @ ('#' | 'b')) = chars.peek() {
            let offset = if accidental == '#' { 1 } else { -1 };
            chars.next();
            semitones += offset;
            if chars.next_if_eq(&accidental).is_some() {
                semitones += offset;
            }
        }
        let octave: i32 = chars.collect::<String>().parse().ok()?;
        (-9..=9).contains(&octave).then(|| {
            let midi = 12 * (octave + 1) + semitones;
            440. * 2_f32.powf((midi - 69) as f32 / 12.)
        })
    }
}

#[derive(Deserialize)]
struct Note(Instrument, Pitch, f32, f32, f32);

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Swish {
    Up,
    Down,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    notes: Vec<Note>,
    swish: Option<Swish>,
}

impl Cue {
    pub fn parse(json: &str) -> Result<Self> {
        ensure!(json.len() <= MAX_CUE_LENGTH, t_with("native.state.notifications.tone.keepCueUnder", &[("max", &MAX_CUE_LENGTH)]));
        let cue: Self = serde_json::from_str(json).context(t("native.state.notifications.tone.invalidCueJson"))?;
        ensure!((1..=48).contains(&cue.notes.len()), t("native.state.notifications.tone.useBetween1And48"));
        for (index, Note(_, pitch, at, length, velocity)) in cue.notes.iter().enumerate() {
            if pitch.frequency().is_none() || !(0. ..=4.).contains(at) || !(0.01..=4.).contains(length)
                || at + length > 5. || !(0. ..=1.).contains(velocity)
            {
                bail!(t_with("native.state.notifications.tone.checkPitchStartLengthAnd", &[("index", &(index + 1))]));
            }
        }
        Ok(cue)
    }

    /// Renders interleaved stereo through the web client's chain: instruments -> lowpass -> reverb -> limiter -> gain ->
    /// safety limiter. Knock skips the lowpass and reverb. The master volume is applied later by the player.
    pub fn render(&self) -> Vec<f32> {
        let swish_end = if self.swish.is_some() { voices::swish_duration() } else { 0. };
        let end = self.notes.iter().map(|Note(instrument, _, at, length, _)| at + instrument.duration(*length)).fold(swish_end, f32::max);
        let mut filtered = vec![0.; frames(end)];
        let mut direct = vec![0.; frames(end)];
        for Note(instrument, pitch, at, length, velocity) in &self.notes {
            let Some(hz) = pitch.frequency() else { continue };
            let bus = if instrument.filtered() { &mut filtered } else { &mut direct };
            let start = frames(*at);
            let stop = (start + frames(instrument.duration(*length))).min(bus.len());
            instrument.play(hz, *length, *velocity, &mut bus[start..stop]);
        }
        if let Some(swish) = self.swish {
            let (from, to) = match swish { Swish::Up => (500., 3_200.), Swish::Down => (3_200., 500.) };
            voices::swish(from, to, &mut filtered);
        }

        let mut lowpass = Biquad::default();
        lowpass.set_lowpass(5_200., 1.);
        let filtered: Vec<f32> = filtered.into_iter().map(|sample| lowpass.process(sample)).collect();
        let [left, right] = effects::reverb(&filtered);
        // Leave room for both compressors' 6 ms pre-delay.
        let length = left.len() + frames(0.012);
        let mut samples = vec![0.; length * 2];
        for (index, frame) in samples.chunks_exact_mut(2).enumerate() {
            let direct = direct.get(index).copied().unwrap_or(0.);
            frame[0] = left.get(index).copied().unwrap_or(0.) + direct;
            frame[1] = right.get(index).copied().unwrap_or(0.) + direct;
        }
        Compressor::new(-8.).process(&mut samples);
        for sample in &mut samples {
            *sample *= 0.55;
        }
        Compressor::new(-1.).process(&mut samples);

        // Trim the silent tail and keep a 48-note custom cue from clipping.
        let audible = samples.iter().rposition(|sample| sample.abs() > 1e-4).map_or(0, |index| index / 2 + 1);
        samples.truncate(audible * 2);
        for sample in &mut samples {
            *sample = sample.clamp(-1., 1.);
        }
        samples
    }
}

fn frames(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE as f32).ceil() as usize
}

// Built-in note sequences from frontend/src/lib/ui-sounds.ts.
pub fn builtin(sound: Sound) -> &'static str {
    match sound {
        Sound::Connect => r#"{"notes": [["pad", "C4", 0, 0.5, 0.5], ["bell", "C5", 0, 0.3, 0.45], ["bell", "E5", 0.08, 0.3, 0.45], ["bell", "G5", 0.16, 0.45, 0.5]]}"#,
        Sound::Disconnect => r#"{"notes": [["bell", "G5", 0, 0.25, 0.4], ["bell", "E5", 0.08, 0.25, 0.4], ["bell", "C5", 0.16, 0.4, 0.4], ["pad", "C4", 0.16, 0.45, 0.4]]}"#,
        Sound::Channel => r#"{"notes": [["pad", "C4", 0, 0.45, 0.4], ["bell", "C5", 0, 0.25, 0.4], ["bell", "E5", 0.08, 0.25, 0.4], ["bell", "G5", 0.16, 0.4, 0.4]]}"#,
        Sound::MemberJoined => r#"{"notes": [["pad", "C4", 0, 0.35, 0.25], ["bell", "C5", 0, 0.2, 0.3], ["bell", "G5", 0.09, 0.35, 0.3]]}"#,
        Sound::MemberLeft => r#"{"notes": [["bell", "G5", 0, 0.2, 0.3], ["bell", "C5", 0.09, 0.35, 0.3], ["pad", "C4", 0.09, 0.35, 0.25]]}"#,
        Sound::Mute => r#"{"notes": [["pluck", "A4", 0, 0.07, 0.6], ["pluck", "E4", 0.07, 0.1, 0.55]]}"#,
        Sound::Unmute => r#"{"notes": [["pluck", "E4", 0, 0.07, 0.55], ["pluck", "A4", 0.07, 0.1, 0.6]]}"#,
        Sound::Deafen => r#"{"notes": [["pluck", "D4", 0, 0.08, 0.6], ["pluck", "A3", 0.08, 0.14, 0.6], ["pad", "A2", 0.08, 0.25, 0.35]]}"#,
        Sound::Undeafen => r#"{"notes": [["pad", "A2", 0, 0.2, 0.3], ["pluck", "A3", 0, 0.08, 0.6], ["pluck", "D4", 0.08, 0.14, 0.6]]}"#,
        Sound::Message => r#"{"notes": [["bell", "A5", 0, 0.12, 0.3], ["bell", "E6", 0.06, 0.22, 0.25]]}"#,
        Sound::DirectMessage => r#"{"notes": [["bell", "E5", 0, 0.18, 0.5], ["bell", "G5", 0.09, 0.18, 0.5], ["bell", "C6", 0.18, 0.5, 0.55]]}"#,
        Sound::Mention => r#"{"notes": [["bell", "C6", 0, 0.14, 0.45], ["bell", "G6", 0.08, 0.14, 0.4], ["bell", "C6", 0.2, 0.3, 0.35]]}"#,
        Sound::Poke => r#"{"notes": [["knock", "G2", 0, 0.12, 0.8], ["knock", "G2", 0.13, 0.12, 0.65], ["bell", "G6", 0.26, 0.35, 0.4], ["bell", "D6", 0.26, 0.35, 0.3]]}"#,
        Sound::Afk => r#"{"notes": [["bell", "E5", 0, 0.3, 0.4], ["pad", "E4", 0, 0.35, 0.45], ["bell", "C5", 0.2, 0.3, 0.35], ["pad", "C4", 0.2, 0.35, 0.4], ["bell", "G4", 0.4, 0.5, 0.3], ["pad", "G3", 0.4, 0.6, 0.35]]}"#,
        Sound::Back => r#"{"notes": [["pad", "G3", 0, 0.3, 0.35], ["pad", "C4", 0.15, 0.3, 0.4], ["bell", "E5", 0.3, 0.4, 0.4]]}"#,
        Sound::ScreenShareStart => r#"{"swish": "up", "notes": [["pluck", "G4", 0.05, 0.08, 0.45], ["pluck", "C5", 0.12, 0.08, 0.5], ["bell", "G5", 0.19, 0.35, 0.45]]}"#,
        Sound::ScreenShareStop => r#"{"swish": "down", "notes": [["bell", "G5", 0, 0.2, 0.35], ["pluck", "C5", 0.08, 0.08, 0.45], ["pluck", "G4", 0.15, 0.12, 0.45]]}"#,
        Sound::ScreenShareViewerJoined => r#"{"notes": [["pluck", "E5", 0, 0.08, 0.45], ["bell", "A5", 0.09, 0.24, 0.4]]}"#,
        Sound::ScreenShareViewerLeft => r#"{"notes": [["bell", "A5", 0, 0.16, 0.35], ["pluck", "E5", 0.09, 0.12, 0.4]]}"#,
        Sound::CameraStart => r#"{"notes": [["bell", "D5", 0, 0.2, 0.4], ["bell", "A5", 0.08, 0.35, 0.45]]}"#,
        Sound::CameraStop => r#"{"notes": [["bell", "A5", 0, 0.2, 0.4], ["bell", "D5", 0.08, 0.35, 0.4]]}"#,
        Sound::TalkRequest => r#"{"notes": [["pluck", "E5", 0, 0.08, 0.5], ["bell", "B5", 0.08, 0.2, 0.4], ["bell", "E6", 0.18, 0.3, 0.35]]}"#,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes every built-in cue as a float WAV, to compare against the web client's Tone.js renders:
    /// `KORERO_TONE_DUMP=/tmp/rust cargo test tone::tests::dump -- --ignored`
    #[test]
    #[ignore]
    fn dump() {
        let directory = std::path::PathBuf::from(std::env::var("KORERO_TONE_DUMP").expect("set KORERO_TONE_DUMP"));
        std::fs::create_dir_all(&directory).unwrap();
        for &sound in Sound::ALL {
            let samples = Cue::parse(builtin(sound)).unwrap().render();
            let mut wav = Vec::with_capacity(44 + samples.len() * 4);
            let data = (samples.len() * 4) as u32;
            for chunk in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt ", &16_u32.to_le_bytes(), &3_u16.to_le_bytes(),
                &CHANNELS.to_le_bytes(), &SAMPLE_RATE.to_le_bytes(), &(SAMPLE_RATE * 8).to_le_bytes(), &8_u16.to_le_bytes(),
                &32_u16.to_le_bytes(), b"data", &data.to_le_bytes()]
            {
                wav.extend_from_slice(chunk);
            }
            wav.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
            std::fs::write(directory.join(format!("{}.wav", sound.name())), wav).unwrap();
        }
    }
}
