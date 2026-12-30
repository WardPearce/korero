//! The web client's effects chain: Web Audio biquads, Tone's `Reverb` and Chromium's `DynamicsCompressor`.

use std::f32::consts::{FRAC_PI_2, TAU};

use realfft::RealFftPlanner;

use super::voices::Noise;
use super::SAMPLE_RATE;

const RATE: f32 = SAMPLE_RATE as f32;

/// A Web Audio `BiquadFilterNode`, with coefficients from the spec.
#[derive(Default)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Biquad {
    fn set(&mut self, b: [f32; 3], a: [f32; 3]) {
        self.b = b.map(|b| b / a[0]);
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    /// Web Audio reads a lowpass Q in decibels.
    pub fn set_lowpass(&mut self, hz: f32, q_db: f32) {
        let w0 = TAU * hz / RATE;
        let alpha = w0.sin() / (2. * 10_f32.powf(q_db / 20.));
        let cos = w0.cos();
        self.set([(1. - cos) / 2., 1. - cos, (1. - cos) / 2.], [1. + alpha, -2. * cos, 1. - alpha]);
    }

    pub fn set_bandpass(&mut self, hz: f32, q: f32) {
        let w0 = TAU * hz / RATE;
        let alpha = w0.sin() / (2. * q);
        self.set([alpha, 0., -alpha], [1. + alpha, -2. * w0.cos(), 1. - alpha]);
    }

    pub fn process(&mut self, input: f32) -> f32 {
        let output = self.b[0] * input + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [input, self.x[0]];
        self.y = [output, self.y[0]];
        output
    }
}

/// Tone's `Reverb({ decay: 0.9, preDelay: 0.012, wet: 0.16 })` on a mono input, returned as stereo channels.
pub fn reverb(input: &[f32]) -> [Vec<f32>; 2] {
    const DECAY: f32 = 0.9;
    const PRE_DELAY: f32 = 0.012;
    const WET: f32 = 0.16;
    let length = ((DECAY + PRE_DELAY) * RATE) as usize;
    let time_constant = (DECAY + 1.).ln() / 200_f32.ln();
    let mut noise = Noise::new(0x0E7E_4B);
    let response: [Vec<f32>; 2] = std::array::from_fn(|_| {
        (0..length)
            .map(|index| {
                let time = index as f32 / RATE;
                let white = noise.next();
                if time < PRE_DELAY { 0. } else { white * (-(time - PRE_DELAY) / time_constant).exp() }
            })
            .collect()
    });
    // ConvolverNode's `normalize`, from the Web Audio spec.
    let power = (response.iter().flatten().map(|x| x * x).sum::<f32>() / (2 * length) as f32).sqrt().max(0.000125);
    let scale = 0.00125 / power * 44_100. / RATE;
    // Tone's CrossFade is equal-power.
    let (dry, wet) = ((WET * FRAC_PI_2).cos(), (WET * FRAC_PI_2).sin());
    response.map(|response| {
        convolve(input, &response).into_iter().enumerate()
            .map(|(index, sample)| sample * scale * wet + input.get(index).copied().unwrap_or(0.) * dry)
            .collect()
    })
}

fn convolve(signal: &[f32], response: &[f32]) -> Vec<f32> {
    let length = signal.len() + response.len() - 1;
    let size = length.next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let (forward, inverse) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let spectrum = |input: &[f32]| {
        let mut buffer = forward.make_input_vec();
        buffer[..input.len()].copy_from_slice(input);
        let mut spectrum = forward.make_output_vec();
        forward.process(&mut buffer, &mut spectrum).expect("FFT sizes match");
        spectrum
    };
    let mut product: Vec<_> = spectrum(signal).into_iter().zip(spectrum(response)).map(|(a, b)| a * b / size as f32).collect();
    let mut output = inverse.make_output_vec();
    inverse.process(&mut product, &mut output).expect("FFT sizes match");
    output.truncate(length);
    output
}

/// Chromium's `DynamicsCompressor` with Tone's `Limiter` settings: a 30 dB knee, ratio 20, 3 ms attack, 10 ms release,
/// 6 ms pre-delay and automatic makeup gain. It starts settled, as it is in the app by the time a cue plays.
pub struct Compressor {
    linear_threshold: f32,
    knee_threshold: f32,
    knee_threshold_db: f32,
    knee_output_db: f32,
    slope: f32,
    k: f32,
}

fn to_db(linear: f32) -> f32 {
    if linear <= 0. { -1000. } else { 20. * linear.log10() }
}

fn from_db(db: f32) -> f32 {
    10_f32.powf(db / 20.)
}

impl Compressor {
    const KNEE: f32 = 30.;
    const RATIO: f32 = 20.;
    const ATTACK: f32 = 0.003;
    const RELEASE: f32 = 0.01;
    const PRE_DELAY: f32 = 0.006;

    pub fn new(threshold_db: f32) -> Self {
        let mut compressor = Self {
            linear_threshold: from_db(threshold_db),
            knee_threshold_db: threshold_db + Self::KNEE,
            knee_threshold: from_db(threshold_db + Self::KNEE),
            knee_output_db: 0.,
            slope: 1. / Self::RATIO,
            k: 0.,
        };
        compressor.k = compressor.k_at_slope(1. / Self::RATIO);
        compressor.knee_output_db = to_db(compressor.knee_curve(compressor.knee_threshold, compressor.k));
        compressor
    }

    fn knee_curve(&self, x: f32, k: f32) -> f32 {
        if x < self.linear_threshold { x } else { self.linear_threshold + (1. - (-k * (x - self.linear_threshold)).exp()) / k }
    }

    fn saturate(&self, x: f32) -> f32 {
        if x < self.knee_threshold {
            self.knee_curve(x, self.k)
        } else {
            from_db(self.knee_output_db + self.slope * (to_db(x) - self.knee_threshold_db))
        }
    }

    fn k_at_slope(&self, desired: f32) -> f32 {
        let x = self.knee_threshold;
        let slope_at = |k: f32| {
            let x2 = x * 1.001;
            (to_db(self.knee_curve(x2, k)) - to_db(self.knee_curve(x, k))) / (to_db(x2) - to_db(x))
        };
        let (mut low, mut high, mut k) = (0.1_f32, 10_000_f32, 5_f32);
        for _ in 0..15 {
            if slope_at(k) < desired { high = k } else { low = k }
            k = (low * high).sqrt();
        }
        k
    }

    /// Compresses interleaved stereo in place.
    pub fn process(&self, samples: &mut [f32]) {
        let makeup = (1. / self.saturate(1.)).powf(0.6);
        let attack_frames = Self::ATTACK * RATE;
        let release_frames = Self::RELEASE * RATE;
        let saturation_release_frames = 0.0025 * RATE;
        let zones = [0.09, 0.16, 0.42, 0.98].map(|zone| release_frames * zone);
        let [y1, y2, y3, y4] = zones;
        let a = 0.999_999_999_999_999_8 * y1 + 1.843_221_968_432_392_3e-16 * y2 - 1.937_339_435_167_642_3e-16 * y3 + 8.824_516_011_816_245e-18 * y4;
        let b = -1.578_832_035_284_588_8 * y1 + 2.330_583_703_207_428_6 * y2 - 0.914_119_420_484_042_9 * y3 + 0.162_367_752_561_203_2 * y4;
        let c = 0.533_414_286_910_642_4 * y1 - 1.272_736_789_213_631 * y2 + 0.925_885_604_220_751_2 * y3 - 0.186_563_101_917_762_26 * y4;
        let d = 0.087_834_631_382_072_34 * y1 - 0.169_416_296_792_562_2 * y2 + 0.085_880_579_515_952_72 * y3 - 0.004_298_914_105_462_83 * y4;
        let e = -0.042_416_883_008_123_074 * y1 + 0.111_569_382_798_760_2 * y2 - 0.097_646_763_252_658_72 * y3 + 0.028_494_263_462_021_576 * y4;

        let delay = (Self::PRE_DELAY * RATE) as usize;
        let input = samples.to_vec();
        let frames = input.len() / 2;
        let (mut detector, mut gain, mut max_attack_db) = (1_f32, 1_f32, -1_f32);
        for division in (0..frames).step_by(32) {
            let scaled_desired = detector.asin() / FRAC_PI_2;
            let mut difference_db = to_db(gain / scaled_desired);
            let envelope_rate = if scaled_desired > gain {
                max_attack_db = -1.;
                if !difference_db.is_finite() { difference_db = -1. }
                let x = 0.25 * (difference_db.clamp(-12., 0.) + 12.);
                let frames = a + b * x + c * x.powi(2) + d * x.powi(3) + e * x.powi(4);
                from_db(5. / frames)
            } else {
                if !difference_db.is_finite() { difference_db = 1. }
                if max_attack_db == -1. || max_attack_db < difference_db { max_attack_db = difference_db }
                1. - (0.25 / max_attack_db.max(0.5)).powf(1. / attack_frames)
            };
            for frame in division..(division + 32).min(frames) {
                let level = input[frame * 2].abs().max(input[frame * 2 + 1].abs());
                let attenuation = if level <= 0.0001 { 1. } else { self.saturate(level) / level };
                let release_rate = from_db((-to_db(attenuation)).max(2.) / saturation_release_frames) - 1.;
                let rate = if attenuation > detector { release_rate } else { 1. };
                detector = (detector + (attenuation - detector) * rate).min(1.);
                if !detector.is_finite() { detector = 1. }
                if envelope_rate < 1. {
                    gain += (scaled_desired - gain) * envelope_rate;
                } else {
                    gain = (gain * envelope_rate).min(1.);
                }
                let total = makeup * (FRAC_PI_2 * gain).sin();
                for channel in 0..2 {
                    samples[frame * 2 + channel] = frame.checked_sub(delay).map_or(0., |from| input[from * 2 + channel]) * total;
                }
            }
        }
    }
}
