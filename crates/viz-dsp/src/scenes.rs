//! Ready-made synthetic scenes (CLAUDE.md §11.1): a signal together with the true times of
//! its hits, so a test or `viz-cli synth` can say what the analysis should find. Built from
//! the generators in [`crate::synth`]; deterministic (G13) and never from recordings (G6).
//! All scenes are mono at [`SAMPLE_RATE_HZ`].

use crate::synth::{self, add_at};

/// Sample rate of every scene, in Hz.
pub const SAMPLE_RATE_HZ: f32 = 48_000.0;

/// What a hit in a scene is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Kick,
    Snare,
    Hat,
    /// A short click of a click track.
    Click,
    /// A burst of white noise.
    Burst,
}

impl HitKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Kick => "kick",
            Self::Snare => "snare",
            Self::Hat => "hat",
            Self::Click => "click",
            Self::Burst => "burst",
        }
    }
}

/// One hit: the sample at which it starts, and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub at_sample: usize,
    pub kind: HitKind,
}

/// A signal and the hits in it, in time order.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub signal: Vec<f32>,
    pub hits: Vec<Hit>,
}

/// Samples in `seconds`.
fn samples(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE_HZ).round() as usize
}

/// Samples in one beat at `bpm`.
pub fn beat_samples(bpm: f32) -> usize {
    (60.0 / bpm * SAMPLE_RATE_HZ).round() as usize
}

/// `hit(i)` placed every `every` samples, starting at 0.
fn pattern(seconds: f32, every: usize, kind: HitKind, hit: &dyn Fn(usize) -> Vec<f32>) -> Scene {
    let mut signal = vec![0.0; samples(seconds)];
    let mut hits = Vec::new();
    for i in 0..signal.len() / every {
        add_at(&mut signal, &hit(i), i * every);
        hits.push(Hit {
            at_sample: i * every,
            kind,
        });
    }
    Scene { signal, hits }
}

pub fn silence(seconds: f32) -> Scene {
    Scene {
        signal: vec![0.0; samples(seconds)],
        hits: Vec::new(),
    }
}

/// A steady sine.
pub fn sine(hz: f32, amplitude: f32, seconds: f32) -> Scene {
    Scene {
        signal: synth::sine(hz, amplitude, SAMPLE_RATE_HZ, samples(seconds)),
        hits: Vec::new(),
    }
}

/// A 100 ms burst of white noise (peak 0.3) at the start of every second, silence between.
pub fn noise_bursts(seconds: f32) -> Scene {
    let burst_length = samples(0.1);
    pattern(seconds, samples(1.0), HitKind::Burst, &|i| {
        synth::white_noise(i as u32 + 1, 0.3, burst_length)
    })
}

/// A click on every beat.
pub fn click_track(seconds: f32, bpm: f32) -> Scene {
    let click = synth::click(SAMPLE_RATE_HZ, 0.8);
    pattern(seconds, beat_samples(bpm), HitKind::Click, &|_| {
        click.clone()
    })
}

/// A kick on every beat, at peak `amplitude`.
pub fn kicks_with_level(seconds: f32, bpm: f32, amplitude: f32) -> Scene {
    let kick = synth::kick(SAMPLE_RATE_HZ, amplitude);
    pattern(seconds, beat_samples(bpm), HitKind::Kick, &|_| kick.clone())
}

/// A kick on every beat (peak 0.5).
pub fn kicks(seconds: f32, bpm: f32) -> Scene {
    kicks_with_level(seconds, bpm, 0.5)
}

/// A snare on every beat (peak 0.4).
pub fn snares(seconds: f32, bpm: f32) -> Scene {
    pattern(seconds, beat_samples(bpm), HitKind::Snare, &|i| {
        synth::snare(SAMPLE_RATE_HZ, 0.4, i as u32 + 1)
    })
}

/// A hat on every eighth note (peak 0.2).
pub fn hats(seconds: f32, bpm: f32) -> Scene {
    pattern(seconds, beat_samples(bpm) / 2, HitKind::Hat, &|i| {
        synth::hat(SAMPLE_RATE_HZ, 0.2, i as u32 + 1)
    })
}

/// Kick on beats 1 and 3, snare on 2 and 4, a hat on every eighth.
pub fn full_beat(seconds: f32, bpm: f32) -> Scene {
    let eighth = beat_samples(bpm) / 2;
    let kick = synth::kick(SAMPLE_RATE_HZ, 0.5);
    let mut signal = vec![0.0; samples(seconds)];
    let mut hits = Vec::new();
    for i in 0..signal.len() / eighth {
        let at = i * eighth;
        add_at(
            &mut signal,
            &synth::hat(SAMPLE_RATE_HZ, 0.15, 100 + i as u32),
            at,
        );
        hits.push(Hit {
            at_sample: at,
            kind: HitKind::Hat,
        });
        match i % 8 {
            0 | 4 => {
                add_at(&mut signal, &kick, at);
                hits.push(Hit {
                    at_sample: at,
                    kind: HitKind::Kick,
                });
            }
            2 | 6 => {
                add_at(
                    &mut signal,
                    &synth::snare(SAMPLE_RATE_HZ, 0.4, 200 + i as u32),
                    at,
                );
                hits.push(Hit {
                    at_sample: at,
                    kind: HitKind::Snare,
                });
            }
            _ => {}
        }
    }
    Scene { signal, hits }
}

/// A steady bass note with its harmonics and a noise bed, under a kick on every beat: the bass
/// is always loud, so only the rise of the kick stands out (the M1 listening finding).
pub fn dense_bass(seconds: f32, bpm: f32) -> Scene {
    let n = samples(seconds);
    let mut signal = synth::sine(55.0, 0.3, SAMPLE_RATE_HZ, n);
    for (multiple, amplitude) in [(2.0, 0.2), (3.0, 0.12), (4.0, 0.08)] {
        add_at(
            &mut signal,
            &synth::sine(55.0 * multiple, amplitude, SAMPLE_RATE_HZ, n),
            0,
        );
    }
    add_at(&mut signal, &synth::white_noise(5, 0.03, n), 0);
    let kick = synth::kick(SAMPLE_RATE_HZ, 0.5);
    let every = beat_samples(bpm);
    let mut hits = Vec::new();
    for i in 0..n / every {
        add_at(&mut signal, &kick, i * every);
        hits.push(Hit {
            at_sample: i * every,
            kind: HitKind::Kick,
        });
    }
    Scene { signal, hits }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_have_the_requested_length_and_hits_on_the_beat() {
        let scene = kicks(4.0, 120.0);
        assert_eq!(scene.signal.len(), 4 * 48_000);
        assert_eq!(scene.hits.len(), 8);
        assert_eq!(scene.hits[1].at_sample, 24_000);
        assert!(scene.hits.iter().all(|h| h.kind == HitKind::Kick));
        assert_eq!(beat_samples(60.0), 48_000);
        assert_eq!(beat_samples(90.0), 32_000);
    }

    #[test]
    fn a_full_beat_has_the_documented_pattern() {
        let scene = full_beat(2.0, 120.0);
        let count = |kind| scene.hits.iter().filter(|h| h.kind == kind).count();
        // 2 s at 120 BPM: 8 eighths, kicks on beats 1 and 3 (indexes 0 and 4), snares on 2 and
        // 4 (2 and 6).
        assert_eq!(
            (
                count(HitKind::Hat),
                count(HitKind::Kick),
                count(HitKind::Snare)
            ),
            (8, 2, 2)
        );
    }

    #[test]
    fn the_other_scenes_hit_where_they_say() {
        assert!(silence(1.0).hits.is_empty());
        assert!(sine(440.0, 0.1, 1.0).hits.is_empty());
        assert_eq!(noise_bursts(3.0).hits.len(), 3);
        assert_eq!(click_track(2.0, 120.0).hits.len(), 4);
        assert_eq!(hats(1.0, 120.0).hits.len(), 4);
        assert_eq!(snares(2.0, 120.0).hits.len(), 4);
        assert_eq!(dense_bass(2.0, 120.0).hits.len(), 4);
    }

    #[test]
    fn scenes_are_deterministic() {
        assert_eq!(full_beat(2.0, 120.0), full_beat(2.0, 120.0));
        assert_eq!(dense_bass(2.0, 120.0), dense_bass(2.0, 120.0));
        assert_eq!(noise_bursts(2.0), noise_bursts(2.0));
    }
}
