//! Golden feature summaries (CLAUDE.md §11.2): a compact, readable description of what the
//! analysis made of a fixed synthetic signal (the drum events with their times, the mean band
//! levels, how many frames were silent). A change that moves them beyond the tolerances is
//! either a regression or a deliberate retune; in the second case the golden files are
//! regenerated (`UPDATE_GOLDEN=1 cargo test -p viz-cli`) and the change is logged in
//! `docs/tuning-log.md` (G10).

use serde::{Deserialize, Serialize};
use viz_dsp::to_dbfs;
use viz_features::{BAND_COUNT, FeatureFrame};

/// One drum event as the page would see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Time of the frame that carried it, in seconds.
    pub t: f64,
    /// `kick`, `snare` or `hat`.
    pub kind: String,
    /// Strength of the onset, 0 to 1.
    pub strength: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Golden {
    pub preset: String,
    pub seconds: f32,
    pub bpm: f32,
    pub frames: usize,
    pub silent_frames: usize,
    /// Mean of each band over all frames, 0 to 1.
    pub band_means: [f32; BAND_COUNT],
    /// Mean RMS level over the frames that are not silent, in dBFS; `null` if all are.
    pub rms_dbfs_mean: Option<f32>,
    pub events: Vec<Event>,
}

/// Summarises frames as a [`Golden`].
pub fn summarize(preset: &str, seconds: f32, bpm: f32, frames: &[FeatureFrame]) -> Golden {
    let mut band_sums = [0.0f64; BAND_COUNT];
    let (mut level_sum, mut loud_frames, mut silent_frames) = (0.0f64, 0usize, 0usize);
    let mut events = Vec::new();
    for frame in frames {
        for (sum, &band) in band_sums.iter_mut().zip(&frame.bands) {
            *sum += f64::from(band);
        }
        if frame.level.silent {
            silent_frames += 1;
        } else {
            level_sum += f64::from(to_dbfs(frame.level.rms));
            loud_frames += 1;
        }
        for (kind, happened) in [
            ("kick", frame.onset.kick),
            ("snare", frame.onset.snare),
            ("hat", frame.onset.hat),
        ] {
            if happened {
                events.push(Event {
                    t: round(frame.t, 3),
                    kind: kind.to_owned(),
                    strength: round(f64::from(frame.onset.strength), 2) as f32,
                });
            }
        }
    }
    let count = frames.len().max(1) as f64;
    Golden {
        preset: preset.to_owned(),
        seconds,
        bpm,
        frames: frames.len(),
        silent_frames,
        band_means: band_sums.map(|s| round(s / count, 3) as f32),
        rms_dbfs_mean: (loud_frames > 0).then(|| round(level_sum / loud_frames as f64, 1) as f32),
        events,
    }
}

fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// How far an analysis may differ from a golden summary and still count as the same.
#[derive(Debug, Clone, Copy)]
pub struct Tolerance {
    /// Event times, seconds. A little over one frame (1/60 s), since an event can move to the
    /// neighbouring frame without anything being wrong.
    pub event_time_s: f64,
    /// Event strengths, 0 to 1.
    pub event_strength: f32,
    /// Mean band levels, 0 to 1.
    pub band_mean: f32,
    /// Mean level, dB.
    pub level_db: f32,
    /// Frame counts.
    pub frame_count: usize,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self {
            event_time_s: 0.02,
            event_strength: 0.35,
            band_mean: 0.05,
            level_db: 0.5,
            frame_count: 3,
        }
    }
}

/// Everything in `actual` that differs from `expected` by more than `tol`; empty when they
/// match.
pub fn compare(actual: &Golden, expected: &Golden, tol: &Tolerance) -> Vec<String> {
    let mut problems = Vec::new();
    if actual.preset != expected.preset
        || actual.seconds != expected.seconds
        || actual.bpm != expected.bpm
    {
        problems.push(format!(
            "different input: {} {} s {} BPM against {} {} s {} BPM",
            actual.preset,
            actual.seconds,
            actual.bpm,
            expected.preset,
            expected.seconds,
            expected.bpm
        ));
    }
    if actual.frames.abs_diff(expected.frames) > tol.frame_count {
        problems.push(format!(
            "{} frames, expected {}",
            actual.frames, expected.frames
        ));
    }
    if actual.silent_frames.abs_diff(expected.silent_frames) > tol.frame_count {
        problems.push(format!(
            "{} silent frames, expected {}",
            actual.silent_frames, expected.silent_frames
        ));
    }
    for (b, (a, e)) in actual
        .band_means
        .iter()
        .zip(&expected.band_means)
        .enumerate()
    {
        if (a - e).abs() > tol.band_mean {
            problems.push(format!("band {b} mean {a}, expected {e}"));
        }
    }
    match (actual.rms_dbfs_mean, expected.rms_dbfs_mean) {
        (Some(a), Some(e)) if (a - e).abs() > tol.level_db => {
            problems.push(format!("mean level {a} dBFS, expected {e}"));
        }
        (None, Some(_)) | (Some(_), None) => {
            problems.push("one side is silent throughout and the other is not".to_owned());
        }
        _ => {}
    }
    for kind in ["kick", "snare", "hat"] {
        let of = |g: &Golden| -> Vec<Event> {
            g.events
                .iter()
                .filter(|e| e.kind == kind)
                .cloned()
                .collect()
        };
        let (a, e) = (of(actual), of(expected));
        if a.len() != e.len() {
            problems.push(format!("{} {kind} events, expected {}", a.len(), e.len()));
            continue;
        }
        for (i, (x, y)) in a.iter().zip(&e).enumerate() {
            if (x.t - y.t).abs() > tol.event_time_s {
                problems.push(format!("{kind} #{i} at {} s, expected {} s", x.t, y.t));
            }
            if (x.strength - y.strength).abs() > tol.event_strength {
                problems.push(format!(
                    "{kind} #{i} strength {}, expected {}",
                    x.strength, y.strength
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use viz_features::{Level, Onset};

    fn frame(seq: u64, kick: bool, silent: bool) -> FeatureFrame {
        let mut f = FeatureFrame::silent(seq, seq as f64 / 60.0);
        f.level = Level {
            rms: if silent { 0.0 } else { 0.1 },
            peak: 0.2,
            agc_gain_db: 0.0,
            silent,
        };
        f.bands = [0.5; BAND_COUNT];
        f.onset = Onset {
            strength: if kick { 0.8 } else { 0.0 },
            kick,
            snare: false,
            hat: false,
        };
        f
    }

    #[test]
    fn a_summary_counts_frames_events_and_levels() {
        let frames = [
            frame(0, false, true),
            frame(1, true, false),
            frame(2, false, false),
        ];
        let g = summarize("kicks", 1.0, 120.0, &frames);
        assert_eq!((g.frames, g.silent_frames), (3, 1));
        assert_eq!(g.band_means, [0.5; BAND_COUNT]);
        assert_eq!(g.rms_dbfs_mean, Some(-20.0));
        assert_eq!(g.events.len(), 1);
        assert_eq!(
            (g.events[0].kind.as_str(), g.events[0].strength),
            ("kick", 0.8)
        );
        assert!((g.events[0].t - 1.0 / 60.0).abs() < 1e-3);
    }

    #[test]
    fn a_summary_matches_itself_and_survives_a_json_round_trip() {
        let frames = [frame(0, true, false), frame(1, false, false)];
        let g = summarize("kicks", 1.0, 120.0, &frames);
        let back: Golden = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
        assert!(compare(&g, &back, &Tolerance::default()).is_empty());
    }

    #[test]
    fn differences_beyond_the_tolerance_are_named() {
        let tol = Tolerance::default();
        let base = summarize(
            "kicks",
            1.0,
            120.0,
            &[frame(0, true, false), frame(30, true, false)],
        );
        let mut shifted = base.clone();
        shifted.events[1].t += 0.01;
        assert!(compare(&shifted, &base, &tol).is_empty(), "within a frame");
        shifted.events[1].t += 0.05;
        assert!(compare(&shifted, &base, &tol)[0].contains("kick #1"));

        let mut missing = base.clone();
        missing.events.pop();
        assert!(compare(&missing, &base, &tol)[0].contains("1 kick events, expected 2"));

        let mut louder = base.clone();
        louder.band_means[2] += 0.2;
        assert!(compare(&louder, &base, &tol)[0].contains("band 2"));

        let mut quieter = base.clone();
        quieter.rms_dbfs_mean = Some(-30.0);
        assert!(compare(&quieter, &base, &tol)[0].contains("mean level"));

        let mut other = base.clone();
        other.preset = "snares".to_owned();
        assert!(compare(&other, &base, &tol)[0].contains("different input"));
    }
}
