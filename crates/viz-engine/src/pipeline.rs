//! The analysis-thread side of the engine (§4.2). It is driven by an explicit clock (arrival
//! and `now` times passed in), so it can be tested without audio hardware or real time.

use viz_dsp::{Analysis, Analyzer, ConfigError, DspConfig};
use viz_features::{FeatureFrame, Level, SCHEMA_VERSION};

/// Settings for [`Pipeline`].
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineConfig {
    pub dsp: DspConfig,
    /// FeatureFrames per second sent on to the renderer (§4.2: about 60).
    pub frame_rate_hz: f64,
    /// With no packet for this long, the input counts as silent and silent frames are sent on
    /// the frame clock instead, in seconds. System-mix loopback delivers nothing at all while
    /// nothing plays (spike S2, finding 1), and the renderer must not freeze.
    pub silence_gap_s: f64,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            dsp: DspConfig::default(),
            frame_rate_hz: 60.0,
            silence_gap_s: 0.05,
        }
    }
}

/// Where a frame came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOrigin {
    /// Analysed audio.
    Audio,
    /// Filled in because no audio arrived (always silent).
    Gap,
}

/// Picks which candidate frames go out: at most one per frame period, with strictly
/// increasing `t`.
struct Emitter {
    period_s: f64,
    next_emit_s: f64,
    last_t: f64,
    seq: u64,
}

impl Emitter {
    fn offer(
        &mut self,
        t: f64,
        make: impl FnOnce(u64, f64) -> FeatureFrame,
        origin: FrameOrigin,
        out: &mut impl FnMut(FeatureFrame, FrameOrigin),
    ) {
        if t <= self.last_t || t < self.next_emit_s {
            return;
        }
        // Stay on the frame grid, but after a jump (a gap, or the very first frame) restart
        // the grid from `t` instead of emitting a burst to catch up.
        self.next_emit_s = if t - self.next_emit_s > self.period_s {
            t + self.period_s
        } else {
            self.next_emit_s + self.period_s
        };
        self.last_t = t;
        out(make(self.seq, t), origin);
        self.seq += 1;
    }
}

fn frame_from(a: &Analysis, seq: u64, t: f64) -> FeatureFrame {
    FeatureFrame {
        schema_version: SCHEMA_VERSION,
        t,
        seq,
        level: Level {
            rms: a.rms,
            peak: a.peak,
            silent: a.silent,
        },
        bands: a.bands,
        spectrum: a.spectrum,
    }
}

pub struct Pipeline {
    analyzer: Analyzer,
    emitter: Emitter,
    sample_rate_hz: f64,
    silence_gap_s: f64,
    /// Samples pushed into the analyzer so far (the analyzer counts from the same zero).
    pushed: u64,
    /// Arrival time of the latest packet, if any arrived yet.
    last_packet_s: Option<f64>,
}

impl Pipeline {
    pub fn new(config: PipelineConfig) -> Result<Self, ConfigError> {
        if !(config.frame_rate_hz.is_finite() && config.frame_rate_hz > 0.0) {
            return Err(ConfigError("frame_rate_hz must be positive"));
        }
        if !(config.silence_gap_s.is_finite() && config.silence_gap_s >= 0.0) {
            return Err(ConfigError("silence_gap_s must be zero or more"));
        }
        let sample_rate_hz = f64::from(config.dsp.sample_rate_hz);
        Ok(Self {
            analyzer: Analyzer::new(config.dsp)?,
            emitter: Emitter {
                period_s: 1.0 / config.frame_rate_hz,
                next_emit_s: f64::NEG_INFINITY,
                last_t: f64::NEG_INFINITY,
                seq: 0,
            },
            sample_rate_hz,
            silence_gap_s: config.silence_gap_s,
            pushed: 0,
            last_packet_s: None,
        })
    }

    /// Adds one packet of mono samples, in up to two pieces as the ring hands them over, that
    /// arrived at `arrival_s`. The packet's newest sample is taken to have been captured then,
    /// and every frame's `t` is the capture time of the newest sample it covers.
    pub fn push_packet(
        &mut self,
        pieces: [&[f32]; 2],
        arrival_s: f64,
        out: &mut impl FnMut(FeatureFrame, FrameOrigin),
    ) {
        let count = (pieces[0].len() + pieces[1].len()) as u64;
        if count == 0 {
            return;
        }
        let newest = self.pushed + count - 1;
        let sample_rate_hz = self.sample_rate_hz;
        let Self {
            analyzer, emitter, ..
        } = self;
        for piece in pieces {
            analyzer.push(piece, |a| {
                let t = arrival_s - (newest - a.end_sample) as f64 / sample_rate_hz;
                emitter.offer(t, |seq, t| frame_from(a, seq, t), FrameOrigin::Audio, out);
            });
        }
        self.pushed += count;
        self.last_packet_s = Some(arrival_s);
    }

    /// Call every few milliseconds. Once no packet has arrived for `silence_gap_s` (or none
    /// ever did), sends a silent frame whenever one is due on the frame clock.
    pub fn idle(&mut self, now_s: f64, out: &mut impl FnMut(FeatureFrame, FrameOrigin)) {
        let quiet = self
            .last_packet_s
            .is_none_or(|t| now_s - t >= self.silence_gap_s);
        if quiet {
            self.emitter
                .offer(now_s, FeatureFrame::silent, FrameOrigin::Gap, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;
    /// Mono samples per 10 ms packet at 48 kHz, as WASAPI delivers them (spike S2).
    const PACKET: usize = 480;
    /// How often the engine's analysis thread calls `idle`, in seconds.
    const POLL_S: f64 = 0.004;
    const PERIOD_S: f64 = 1.0 / 60.0;

    fn tone(seconds: f64) -> Vec<f32> {
        (0..(seconds * SR) as usize)
            .map(|i| 0.5 * (std::f64::consts::TAU * 440.0 * i as f64 / SR).sin() as f32)
            .collect()
    }

    type Frames = Vec<(FeatureFrame, FrameOrigin)>;

    /// Feeds `signal` in real-time-sized packets starting at `start_s`, polling `idle` after
    /// each one as the engine does. Returns the time of the last packet.
    fn feed(p: &mut Pipeline, signal: &[f32], start_s: f64, out: &mut Frames) -> f64 {
        let mut sent = 0usize;
        let mut arrival = start_s;
        for packet in signal.chunks(PACKET) {
            sent += packet.len();
            arrival = start_s + sent as f64 / SR;
            p.push_packet([packet, &[]], arrival, &mut |f, o| out.push((f, o)));
            p.idle(arrival, &mut |f, o| out.push((f, o)));
        }
        arrival
    }

    /// Calls `idle` every POLL_S from `from_s` to `to_s` with no packets.
    fn wait(p: &mut Pipeline, from_s: f64, to_s: f64, out: &mut Frames) {
        let mut now = from_s;
        while now < to_s {
            now += POLL_S;
            p.idle(now, &mut |f, o| out.push((f, o)));
        }
    }

    fn pipeline() -> Pipeline {
        Pipeline::new(PipelineConfig::default()).unwrap()
    }

    fn assert_increasing(frames: &Frames) {
        for w in frames.windows(2) {
            assert!(
                w[1].0.t > w[0].0.t,
                "t went from {} to {}",
                w[0].0.t,
                w[1].0.t
            );
            assert_eq!(w[1].0.seq, w[0].0.seq + 1);
        }
    }

    #[test]
    fn audio_becomes_frames_at_about_60_per_second() {
        let mut p = pipeline();
        let mut out = Vec::new();
        feed(&mut p, &tone(2.0), 0.0, &mut out);
        // The first frame needs a full 2048-sample window (43 ms).
        let expected = ((2.0 - 2048.0 / SR) * 60.0) as usize;
        assert!(
            out.len().abs_diff(expected) <= 2,
            "{} frames, expected ~{expected}",
            out.len()
        );
        assert!(
            out.iter()
                .all(|(f, o)| *o == FrameOrigin::Audio && !f.level.silent)
        );
        assert_eq!(out[0].0.seq, 0);
        assert_increasing(&out);

        let gaps: Vec<f64> = out.windows(2).map(|w| w[1].0.t - w[0].0.t).collect();
        let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
        assert!((mean - PERIOD_S).abs() < 0.0005, "mean spacing {mean}");
        // Frames fall on the analysis grid (512 samples = 10.7 ms), so one period plus less
        // than one hop is the widest gap.
        let widest = gaps.iter().copied().fold(0.0, f64::max);
        assert!(
            widest < PERIOD_S + 512.0 / SR + 1e-9,
            "widest spacing {widest}"
        );
    }

    #[test]
    fn frames_carry_the_capture_time_of_their_newest_sample() {
        let mut p = pipeline();
        let mut out = Vec::new();
        let last_arrival = feed(&mut p, &tone(1.0), 10.0, &mut out);
        let last = out.last().unwrap().0;
        // The newest frame covers samples up to within one hop of the last packet.
        assert!(last.t <= last_arrival && last_arrival - last.t < 512.0 / SR + PERIOD_S);
        let band = |f: &FeatureFrame| f.bands;
        assert!(
            band(&last)[2] > band(&last)[4],
            "440 Hz should light the low-mid band"
        );
    }

    #[test]
    fn steady_audio_never_triggers_gap_frames() {
        let mut p = pipeline();
        let mut out = Vec::new();
        feed(&mut p, &tone(1.0), 0.0, &mut out);
        assert!(out.iter().all(|(_, o)| *o == FrameOrigin::Audio));
    }

    #[test]
    fn a_gap_without_packets_is_filled_with_silent_frames_and_audio_resumes() {
        let mut p = pipeline();
        let mut out = Vec::new();
        let end = feed(&mut p, &tone(0.5), 0.0, &mut out);
        let audio_frames = out.len();
        wait(&mut p, end, end + 1.0, &mut out);
        let gap: Vec<_> = out[audio_frames..].to_vec();
        assert!(
            gap.iter()
                .all(|(f, o)| *o == FrameOrigin::Gap && f.level.silent)
        );
        // Silence starts 50 ms after the last packet; then about 60 frames per second.
        let expected = ((1.0 - 0.05) * 60.0) as usize;
        assert!(
            gap.len().abs_diff(expected) <= 2,
            "{} gap frames",
            gap.len()
        );
        assert!(gap[0].0.t >= end + 0.05);

        let resumed_at = out.len();
        feed(&mut p, &tone(0.5), end + 1.0, &mut out);
        assert!(out.len() > resumed_at + 20, "audio frames should resume");
        assert!(
            out[resumed_at..]
                .iter()
                .any(|(_, o)| *o == FrameOrigin::Audio)
        );
        assert_increasing(&out);
    }

    #[test]
    fn silence_before_any_audio_still_produces_frames() {
        let mut p = pipeline();
        let mut out = Vec::new();
        wait(&mut p, 0.0, 0.5, &mut out);
        assert!(out.len() >= 28, "{} frames in 0.5 s", out.len());
        assert!(
            out.iter()
                .all(|(f, o)| *o == FrameOrigin::Gap && f.level.silent)
        );
        assert_increasing(&out);
    }

    #[test]
    fn rejects_bad_settings() {
        let with = |change: fn(&mut PipelineConfig)| {
            let mut c = PipelineConfig::default();
            change(&mut c);
            Pipeline::new(c).is_err()
        };
        assert!(with(|c| c.frame_rate_hz = 0.0));
        assert!(with(|c| c.frame_rate_hz = f64::NAN));
        assert!(with(|c| c.silence_gap_s = -1.0));
        assert!(with(|c| c.dsp.hop_size = 0));
    }
}
