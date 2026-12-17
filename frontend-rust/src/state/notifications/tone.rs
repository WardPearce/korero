use anyhow::{bail, ensure, Context, Result};
use fundsp::prelude32::{bandpass_q, envelope, pink, sine_hz, triangle_hz, AudioUnit};
use serde::Deserialize;

use super::preferences::Sound;

pub const SAMPLE_RATE: u32 = 48_000;
pub const MAX_CUE_LENGTH: usize = 8_000;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Instrument {
    Bell,
    Pluck,
    Pad,
    Knock,
}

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
        ensure!(json.len() <= MAX_CUE_LENGTH, "Keep the cue under {MAX_CUE_LENGTH} bytes.");
        let cue: Self = serde_json::from_str(json).context("Invalid cue JSON")?;
        ensure!((1..=48).contains(&cue.notes.len()), "Use between 1 and 48 notes.");
        for (index, Note(_, pitch, at, length, velocity)) in cue.notes.iter().enumerate() {
            if pitch.frequency().is_none() || !(0. ..=4.).contains(at) || !(0.01..=4.).contains(length)
                || at + length > 5. || !(0. ..=1.).contains(velocity)
            {
                bail!("Check the pitch, start, length and velocity of note {}.", index + 1);
            }
        }
        Ok(cue)
    }

    pub fn render(&self) -> Vec<f32> {
        let end = self.notes.iter().map(|Note(_, _, at, length, _)| at + length + 0.08).fold(0.25_f32, f32::max);
        let mut samples = vec![0.; frames(end)];
        for Note(instrument, pitch, at, length, velocity) in &self.notes {
            let Some(hz) = pitch.frequency() else { continue };
            let hz = hz.min(20_000.);
            let (mut oscillator, attack, decay, release): (Box<dyn AudioUnit>, _, _, _) = match instrument {
                Instrument::Bell => (Box::new(sine_hz(hz) * 0.8 + sine_hz((hz * 2.75).min(20_000.)) * 0.2), 0.006, 3., 0.08),
                Instrument::Pluck => (Box::new(triangle_hz(hz)), 0.004, 6., 0.035),
                Instrument::Pad => (Box::new((sine_hz(hz * 0.997) + sine_hz(hz * 1.003)) * 0.5), 0.04, 1., 0.08),
                Instrument::Knock => (Box::new(sine_hz(hz) * 0.8 + triangle_hz((hz * 1.6).min(20_000.)) * 0.2), 0.003, 12., 0.04),
            };
            oscillator.set_sample_rate(f64::from(SAMPLE_RATE));
            for (index, sample) in samples.iter_mut().skip(frames(*at)).take(frames(length + release)).enumerate() {
                let time = index as f32 / SAMPLE_RATE as f32;
                let rise = (time / attack).min(1.);
                let fall = ((length + release - time) / release).clamp(0., 1.);
                *sample += oscillator.get_mono() * velocity * rise * fall * (-time * decay).exp() * 0.26;
            }
        }
        if let Some(swish) = self.swish {
            let (from, to) = match swish { Swish::Up => (500., 3_200.), Swish::Down => (3_200., 500.) };
            let mut sweep = (pink() | envelope(move |t| from + (to - from) * (t / 0.22).min(1.))) >> bandpass_q(1.4);
            sweep.set_sample_rate(f64::from(SAMPLE_RATE));
            for (index, sample) in samples.iter_mut().take(frames(0.22)).enumerate() {
                let progress = index as f32 / frames(0.22) as f32;
                *sample += sweep.get_mono() * (std::f32::consts::PI * progress).sin() * 0.09;
            }
        }
        // Leave headroom for the 200% volume setting even when a custom cue stacks many notes.
        let peak = samples.iter().fold(0.45_f32, |peak, sample| peak.max(sample.abs()));
        if peak > 0.45 {
            for sample in &mut samples {
                *sample *= 0.45 / peak;
            }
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
