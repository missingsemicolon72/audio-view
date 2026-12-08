//! Deterministic test signals (CLAUDE.md §11.1, synthetic ground truth): drum hits, noise and
//! tones made from formulas, never from recordings (G6). The same inputs always give the same
//! samples (G13): noise comes from a seeded generator, not from the system.
//!
//! Used by the analysis tests, and later by `viz-cli synth`.

use std::f32::consts::TAU;

/// A small deterministic noise source (Numerical Recipes constants), values in `[-1, 1)`.
#[derive(Debug, Clone)]
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub fn sample(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }
}

/// `samples` of white noise with peak amplitude `amplitude`.
pub fn white_noise(seed: u32, amplitude: f32, samples: usize) -> Vec<f32> {
    let mut noise = Noise::new(seed);
    (0..samples).map(|_| amplitude * noise.sample()).collect()
}

/// `samples` of a sine at `frequency_hz`.
pub fn sine(frequency_hz: f32, amplitude: f32, sample_rate_hz: f32, samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| amplitude * (TAU * frequency_hz * i as f32 / sample_rate_hz).sin())
        .collect()
}

/// Scales `samples` so the loudest one is exactly `amplitude`.
fn scale_to_peak(mut samples: Vec<f32>, amplitude: f32) -> Vec<f32> {
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        samples.iter_mut().for_each(|s| *s *= amplitude / peak);
    }
    samples
}

/// One kick drum hit, 300 ms: a sine gliding from 150 Hz down to 50 Hz (20 ms time constant)
/// and fading with a 60 ms time constant. Peak `amplitude`.
pub fn kick(sample_rate_hz: f32, amplitude: f32) -> Vec<f32> {
    let length = (0.3 * sample_rate_hz) as usize;
    let mut phase = 0.0f32;
    let samples = (0..length)
        .map(|i| {
            let t = i as f32 / sample_rate_hz;
            let hz = 50.0 + 100.0 * (-t / 0.02).exp();
            phase = (phase + TAU * hz / sample_rate_hz) % TAU;
            (-t / 0.06).exp() * phase.sin()
        })
        .collect();
    scale_to_peak(samples, amplitude)
}

/// One snare hit, 250 ms: a noise burst (50 ms time constant) over a 190 Hz body (70 ms).
/// Peak `amplitude`.
pub fn snare(sample_rate_hz: f32, amplitude: f32, seed: u32) -> Vec<f32> {
    let length = (0.25 * sample_rate_hz) as usize;
    let mut noise = Noise::new(seed);
    let samples = (0..length)
        .map(|i| {
            let t = i as f32 / sample_rate_hz;
            let burst = 0.8 * (-t / 0.05).exp() * noise.sample();
            let body = 0.4 * (-t / 0.07).exp() * (TAU * 190.0 * t).sin();
            burst + body
        })
        .collect();
    scale_to_peak(samples, amplitude)
}

/// One closed hi-hat hit, 80 ms: noise with its lows removed (each sample minus the one before)
/// fading with a 20 ms time constant. Peak `amplitude`.
pub fn hat(sample_rate_hz: f32, amplitude: f32, seed: u32) -> Vec<f32> {
    let length = (0.08 * sample_rate_hz) as usize;
    let mut noise = Noise::new(seed);
    let mut previous = 0.0f32;
    let samples = (0..length)
        .map(|i| {
            let t = i as f32 / sample_rate_hz;
            let current = noise.sample();
            let high = current - previous;
            previous = current;
            (-t / 0.02).exp() * high
        })
        .collect();
    scale_to_peak(samples, amplitude)
}

/// One click, 5 ms: a Hann-windowed 1 kHz burst, sharp enough for tempo tests. Peak
/// `amplitude`.
pub fn click(sample_rate_hz: f32, amplitude: f32) -> Vec<f32> {
    let length = (0.005 * sample_rate_hz) as usize;
    let samples = (0..length)
        .map(|i| {
            let window = 0.5 * (1.0 - (TAU * i as f32 / (length - 1) as f32).cos());
            window * (TAU * 1_000.0 * i as f32 / sample_rate_hz).sin()
        })
        .collect();
    scale_to_peak(samples, amplitude)
}

/// Adds `hit` into `track` starting at sample `start`; whatever runs past the end is dropped.
pub fn add_at(track: &mut [f32], hit: &[f32], start: usize) {
    for (target, &sample) in track.iter_mut().skip(start).zip(hit) {
        *target += sample;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn hits_have_the_requested_peak_and_are_deterministic() {
        for amplitude in [0.1, 0.5] {
            for hit in [
                kick(SR, amplitude),
                snare(SR, amplitude, 1),
                hat(SR, amplitude, 1),
            ] {
                let peak = hit.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!((peak - amplitude).abs() < 1e-6, "{peak}");
            }
        }
        assert_eq!(snare(SR, 0.3, 7), snare(SR, 0.3, 7));
        assert_ne!(snare(SR, 0.3, 7), snare(SR, 0.3, 8));
        assert_eq!(white_noise(3, 0.2, 100), white_noise(3, 0.2, 100));
    }

    #[test]
    fn a_kick_is_low_and_a_hat_is_high() {
        // Crude spectral tilt: the sign changes per sample tell low from high content.
        let crossings = |s: &[f32]| {
            s.windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count()
        };
        let (k, h) = (kick(SR, 0.5), hat(SR, 0.5, 1));
        assert!(crossings(&k) as f32 / k.len() as f32 > 0.0);
        assert!(
            crossings(&k) < k.len() / 50,
            "a kick should cross zero rarely"
        );
        assert!(crossings(&h) > h.len() / 4, "a hat should cross zero often");
    }

    #[test]
    fn add_at_sums_and_clips_to_the_track() {
        let mut track = vec![1.0; 5];
        add_at(&mut track, &[1.0, 1.0, 1.0], 3);
        assert_eq!(track, [1.0, 1.0, 1.0, 2.0, 2.0]);
        add_at(&mut track, &[5.0], 10); // past the end: nothing
        assert_eq!(track.len(), 5);
    }
}
