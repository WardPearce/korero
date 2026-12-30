//! The four built-in instruments and the swish, ported from the Tone.js voices in `frontend/src/lib/ui-sounds.ts`.
//! Numbers here mirror Tone.js 15 and the Web Audio spec so both clients sound alike.

use std::f32::consts::TAU;

use super::effects::Biquad;
use super::SAMPLE_RATE;

const RATE: f32 = SAMPLE_RATE as f32;

/// A Tone.js `Envelope`: a linear attack, then `setTargetAtTime` decay and release.
#[derive(Clone, Copy)]
pub struct Envelope {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

/// Tone's `exponentialApproachValueAtTime` turns a ramp time into a Web Audio time constant this way.
fn time_constant(ramp: f32) -> f32 {
    (ramp + 1.).ln() / 200_f32.ln()
}

impl Envelope {
    /// The level `time` seconds after a note of `length` seconds started.
    pub fn level(&self, time: f32, length: f32, velocity: f32) -> f32 {
        let held = |time: f32| {
            if time < self.attack {
                velocity * time / self.attack
            } else {
                let floor = velocity * self.sustain;
                floor + (velocity - floor) * (-(time - self.attack) / time_constant(self.decay)).exp()
            }
        };
        if time < length {
            held(time)
        } else {
            held(length) * (-(time - length) / time_constant(self.release)).exp()
        }
    }

    /// How long the note sounds, including its release down to about -80 dB.
    pub fn duration(&self, length: f32) -> f32 {
        length + time_constant(self.release) * 9.2
    }
}

fn decibels(db: f32) -> f32 {
    10_f32.powf(db / 20.)
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Instrument {
    Bell,
    Pluck,
    Pad,
    Knock,
}

const BELL: Envelope = Envelope { attack: 0.002, decay: 0.45, sustain: 0., release: 0.5 };
const BELL_MODULATION: Envelope = Envelope { attack: 0.002, decay: 0.18, sustain: 0., release: 0.2 };
const PLUCK: Envelope = Envelope { attack: 0.003, decay: 0.12, sustain: 0., release: 0.1 };
const PAD: Envelope = Envelope { attack: 0.03, decay: 0.3, sustain: 0.35, release: 0.45 };
const KNOCK: Envelope = Envelope { attack: 0.001, decay: 0.16, sustain: 0., release: 0.05 };
const SWISH: Envelope = Envelope { attack: 0.06, decay: 0.16, sustain: 0., release: 0.06 };

impl Instrument {
    fn envelope(self) -> Envelope {
        match self {
            Self::Bell => BELL,
            Self::Pluck => PLUCK,
            Self::Pad => PAD,
            Self::Knock => KNOCK,
        }
    }

    /// Knock skips the lowpass and reverb, as it does on the web.
    pub fn filtered(self) -> bool {
        !matches!(self, Self::Knock)
    }

    pub fn duration(self, length: f32) -> f32 {
        self.envelope().duration(length)
    }

    /// Adds one note to `out`, which starts at the note's start.
    pub fn play(self, hz: f32, length: f32, velocity: f32, out: &mut [f32]) {
        let envelope = self.envelope();
        let nyquist = RATE / 2.;
        match self {
            // FMSynth: harmonicity 3.01, modulation index 1.6, and Tone's -10 dB on both carrier and modulator.
            Self::Bell => {
                let gain = decibels(-9.) * decibels(-10.);
                let (mut carrier, mut modulator) = (0_f32, 0_f32);
                let modulator_hz = (hz * 3.01).min(nyquist);
                for (index, sample) in out.iter_mut().enumerate() {
                    let time = index as f32 / RATE;
                    let modulation = modulator.sin() * BELL_MODULATION.level(time, length, velocity) * decibels(-10.);
                    *sample += carrier.sin() * envelope.level(time, length, velocity) * gain;
                    carrier = (carrier + TAU * hz * (1. + 1.6 * modulation) / RATE) % TAU;
                    modulator = (modulator + TAU * modulator_hz / RATE) % TAU;
                }
            }
            // A band-limited triangle, like Web Audio's built-in one.
            Self::Pluck => {
                let gain = decibels(-5.);
                let partials: Vec<(f32, f32)> = (0..)
                    .map(|k| 2 * k + 1)
                    .take_while(|&n| n as f32 * hz < nyquist)
                    .map(|n| (n as f32, if n % 4 == 1 { 1. } else { -1. } * 8. / (std::f32::consts::PI.powi(2) * (n * n) as f32)))
                    .collect();
                let mut phase = 0_f32;
                for (index, sample) in out.iter_mut().enumerate() {
                    let time = index as f32 / RATE;
                    let wave: f32 = partials.iter().map(|(n, amplitude)| amplitude * (n * phase).sin()).sum();
                    *sample += wave * envelope.level(time, length, velocity) * gain;
                    phase = (phase + TAU * hz / RATE) % TAU;
                }
            }
            // fatsine: three sines 7 cents apart, phases 120 degrees apart, each at -6 - 3 * 1.1 dB.
            Self::Pad => {
                let gain = decibels(-12.) * decibels(-6. - 3. * 1.1);
                // Tone rotates each periodic wave to sin(x - phase).
                let mut phases = [0., -TAU / 3., -2. * TAU / 3.];
                let rates = [-7_f32, 0., 7.].map(|cents| TAU * hz * 2_f32.powf(cents / 1200.) / RATE);
                for (index, sample) in out.iter_mut().enumerate() {
                    let time = index as f32 / RATE;
                    let wave: f32 = phases.iter().map(|phase: &f32| phase.sin()).sum();
                    *sample += wave * envelope.level(time, length, velocity) * gain;
                    for (phase, rate) in phases.iter_mut().zip(rates) {
                        *phase = (*phase + rate) % TAU;
                    }
                }
            }
            // MembraneSynth: pitch falls exponentially from 3x the note to the note over 30 ms.
            Self::Knock => {
                let gain = decibels(-4.);
                let mut phase = 0_f32;
                for (index, sample) in out.iter_mut().enumerate() {
                    let time = index as f32 / RATE;
                    *sample += phase.sin() * envelope.level(time, length, velocity) * gain;
                    let pitch = hz * 3_f32.powf(1. - (time / 0.03).min(1.));
                    phase = (phase + TAU * pitch.min(nyquist) / RATE) % TAU;
                }
            }
        }
    }
}

/// Pink noise through a bandpass that sweeps exponentially between `from` and `to` over 0.22 s.
pub fn swish(from: f32, to: f32, out: &mut [f32]) {
    let mut noise = PinkNoise::default();
    let mut bandpass = Biquad::default();
    let gain = decibels(-24.);
    let end = (SWISH.duration(0.16) * RATE) as usize;
    for (index, sample) in out.iter_mut().take(end).enumerate() {
        let time = index as f32 / RATE;
        bandpass.set_bandpass(from * (to / from).powf((time / 0.22).min(1.)), 1.4);
        *sample += bandpass.process(noise.next() * SWISH.level(time, 0.16, 1.) * gain);
    }
}

pub fn swish_duration() -> f32 {
    SWISH.duration(0.16)
}

/// A small deterministic white noise source, so renders are repeatable.
pub struct Noise(u64);

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Uniform in -1..1, like `Math.random() * 2 - 1`.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.
    }
}

/// Paul Kellet's refined pink filter, as Tone.js generates its pink noise buffer.
struct PinkNoise {
    white: Noise,
    b: [f32; 7],
}

impl Default for PinkNoise {
    fn default() -> Self {
        Self { white: Noise::new(0x5EED_5715), b: [0.; 7] }
    }
}

impl PinkNoise {
    fn next(&mut self) -> f32 {
        let white = self.white.next();
        let b = &mut self.b;
        b[0] = 0.99886 * b[0] + white * 0.0555179;
        b[1] = 0.99332 * b[1] + white * 0.0750759;
        b[2] = 0.969 * b[2] + white * 0.153852;
        b[3] = 0.8665 * b[3] + white * 0.3104856;
        b[4] = 0.55 * b[4] + white * 0.5329522;
        b[5] = -0.7616 * b[5] - white * 0.016898;
        let out = (b[..6].iter().sum::<f32>() + b[6] + white * 0.5362) * 0.11;
        b[6] = white * 0.115926;
        out
    }
}
