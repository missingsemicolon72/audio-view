//! The analysis-thread side of the engine (§4.2). It is driven by an explicit clock (arrival
//! and `now` times passed in), so it can be tested without audio hardware or real time.

use viz_dsp::{Analysis, Analyzer, ConfigError, DspConfig};
use viz_features::{BAND_COUNT, FeatureFrame, Level, Onset, SCHEMA_VERSION};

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

/// Onset events (§6.3) seen on analysis frames that were not sent, waiting to ride on the next
/// frame that is. The analyzer makes about 94 frames a second and the engine sends 60, so
/// without this a third of the kicks, snares and hats would never reach the renderer.
#[derive(Debug, Default)]
struct PendingOnsets {
    band_onset: [f32; BAND_COUNT],
    onset: Onset,
}

impl PendingOnsets {
    /// Adds the events of one analysis frame: flags are OR-ed, strengths take the largest.
    fn add(&mut self, a: &Analysis) {
        for (mine, &new) in self.band_onset.iter_mut().zip(&a.band_onset) {
            *mine = mine.max(new);
        }
        self.onset.strength = self.onset.strength.max(a.onset.strength);
        self.onset.kick |= a.onset.kick;
        self.onset.snare |= a.onset.snare;
        self.onset.hat |= a.onset.hat;
    }

    /// Hands over everything collected so far and starts empty.
    fn take(&mut self) -> Self {
        std::mem::take(self)
    }
}

fn frame_from(a: &Analysis, onsets: &PendingOnsets, seq: u64, t: f64) -> FeatureFrame {
    FeatureFrame {
        schema_version: SCHEMA_VERSION,
        t,
        seq,
        level: Level {
            rms: a.rms,
            peak: a.peak,
            agc_gain_db: a.agc_gain_db,
            silent: a.silent,
        },
        bands: a.bands,
        band_onset: onsets.band_onset,
        onset: onsets.onset,
        spectrum: a.spectrum,
    }
}

pub struct Pipeline {
    analyzer: Analyzer,
    emitter: Emitter,
    pending: PendingOnsets,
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
            pending: PendingOnsets::default(),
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
            analyzer,
            emitter,
            pending,
            ..
        } = self;
        for piece in pieces {
            analyzer.push(piece, |a| {
                let t = arrival_s - (newest - a.end_sample) as f64 / sample_rate_hz;
                // Every analysis frame's events are collected, whether or not its frame is
                // sent; the frame that is sent takes all of them.
                pending.add(a);
                emitter.offer(
                    t,
                    |seq, t| frame_from(a, &pending.take(), seq, t),
                    FrameOrigin::Audio,
                    out,
                );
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
            let Self {
                emitter, pending, ..
            } = self;
            emitter.offer(
                now_s,
                |seq, t| {
                    // Events from before the gap are stale: a silent frame has none.
                    pending.take();
                    FeatureFrame::silent(seq, t)
                },
                FrameOrigin::Gap,
                out,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use viz_dsp::synth::{self, add_at};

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

    /// A kick every beat and a hat every eighth at 120 BPM, for `drum_seconds`, then a second
    /// of silence so the last events are not cut off by the end of the signal.
    fn drums(drum_seconds: usize) -> Vec<f32> {
        let beat = SR as usize / 2;
        let kick = synth::kick(SR as f32, 0.5);
        let mut signal = vec![0.0; (drum_seconds + 1) * SR as usize];
        for i in 0..drum_seconds * 4 {
            let at = i * beat / 2;
            add_at(&mut signal, &synth::hat(SR as f32, 0.15, i as u32 + 1), at);
            if i % 2 == 0 {
                add_at(&mut signal, &kick, at);
            }
        }
        signal
    }

    #[test]
    fn every_onset_event_reaches_a_frame_that_is_sent() {
        let signal = drums(12);
        // What the analyzer itself reports, at about 94 frames a second.
        let mut analyzer = Analyzer::new(DspConfig::default()).unwrap();
        let (mut kicks, mut hats) = (0, 0);
        analyzer.push(&signal, |a| {
            kicks += usize::from(a.onset.kick);
            hats += usize::from(a.onset.hat);
        });
        assert!(kicks >= 20 && hats >= 20, "{kicks} kicks, {hats} hats");

        // What survives the thinning to 60 frames a second.
        let mut p = pipeline();
        let mut out = Vec::new();
        feed(&mut p, &signal, 0.0, &mut out);
        let sent = |flag: fn(&FeatureFrame) -> bool| out.iter().filter(|(f, _)| flag(f)).count();
        assert_eq!(sent(|f| f.onset.kick), kicks, "kicks lost in the thinning");
        assert_eq!(sent(|f| f.onset.hat), hats, "hats lost in the thinning");
        // A sent frame with an event also says how strong it was, and in which band.
        let hit = out.iter().find(|(f, _)| f.onset.kick).unwrap().0;
        assert!(hit.onset.strength > 0.0);
        assert!(
            hit.band_onset[0].max(hit.band_onset[1]) > 0.0,
            "{:?}",
            hit.band_onset
        );
    }

    #[test]
    fn carried_events_merge_flags_and_keep_the_strongest() {
        let mut analyzer = Analyzer::new(DspConfig::default()).unwrap();
        let mut base = None;
        analyzer.push(&vec![0.0; 4_096], |a| base = Some(*a));
        let base = base.unwrap();
        let with = |strength: f32, band: usize, kick: bool, hat: bool| {
            let mut a = base;
            a.onset = Onset {
                strength,
                kick,
                snare: false,
                hat,
            };
            a.band_onset[band] = strength;
            a
        };
        let mut pending = PendingOnsets::default();
        pending.add(&with(0.4, 1, true, false));
        pending.add(&with(0.9, 5, false, true));
        let merged = pending.take();
        assert!(merged.onset.kick && merged.onset.hat && !merged.onset.snare);
        assert_eq!(merged.onset.strength, 0.9);
        assert_eq!((merged.band_onset[1], merged.band_onset[5]), (0.4, 0.9));
        // Taking empties it.
        assert_eq!(pending.take().onset, Onset::default());
    }

    #[test]
    fn silent_gap_frames_carry_no_events() {
        let mut p = pipeline();
        let mut out = Vec::new();
        let end = feed(&mut p, &drums(3), 0.0, &mut out);
        let before = out.len();
        wait(&mut p, end, end + 1.0, &mut out);
        let gap: Vec<_> = out[before..]
            .iter()
            .filter(|(_, o)| *o == FrameOrigin::Gap)
            .collect();
        assert!(!gap.is_empty());
        assert!(
            gap.iter()
                .all(|(f, _)| f.onset == Onset::default() && f.band_onset == [0.0; BAND_COUNT])
        );
    }

    #[test]
    fn frames_carry_the_agc_gain_readout() {
        let mut p = pipeline();
        let mut out = Vec::new();
        feed(&mut p, &tone(6.0), 0.0, &mut out);
        let last = out.last().unwrap().0;
        // The tone has an RMS of -9.0 dBFS; the nominal level is -20 dBFS.
        let rms_dbfs = 20.0 * last.level.rms.log10();
        let expected = DspConfig::default().agc_nominal_dbfs - rms_dbfs;
        assert!(
            (last.level.agc_gain_db - expected).abs() < 1.0,
            "gain {} dB, expected {expected}",
            last.level.agc_gain_db
        );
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
