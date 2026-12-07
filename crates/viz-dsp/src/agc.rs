//! Automatic gain control (CLAUDE.md §6.2): levels are judged against the recent past, not
//! against a fixed scale. A bass band that is loud all the time reads as "typical" instead of
//! pinned at the maximum, and a quiet track reads like a loud one.
//!
//! Each band (and the whole signal) has a [`LevelTracker`] that follows its long-term level in
//! the power domain. It rises and falls slowly, so a drop after a quiet build still reads
//! bigger than the build (§6.2). [`Agc`] turns an instant level into a 0 to 1 value relative to
//! its tracker, and never amplifies below a noise floor, so silence stays silent.
//!
//! This is a plain exponential moving average with different time constants for rising and
//! falling and a short warm-up; it is not taken from any particular paper or library (G7).

use viz_features::BAND_COUNT;

use crate::config::DspConfig;
use crate::level::SILENCE_DBFS;

/// Converts dBFS to linear power (1.0 = a full-scale sine's amplitude squared).
fn power_from_dbfs(dbfs: f32) -> f32 {
    10f32.powf(dbfs / 10.0)
}

fn dbfs_from_power(power: f32) -> f32 {
    if power <= 0.0 {
        return SILENCE_DBFS;
    }
    (10.0 * power.log10()).max(SILENCE_DBFS)
}

/// The long-term level of one signal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelTracker {
    power: f32,
    updates: u64,
}

impl LevelTracker {
    pub fn new() -> Self {
        Self {
            power: 0.0,
            updates: 0,
        }
    }

    /// Moves the reference toward `level_dbfs`. `rise` and `fall` are the fractions of the
    /// distance covered per update when the level is above or below the reference (0 to 1).
    /// For the first updates the reference is a plain running average, so a track that starts
    /// loud is not read as "far above normal" for the length of the slow time constant.
    pub fn update(&mut self, level_dbfs: f32, rise: f32, fall: f32) {
        let power = power_from_dbfs(level_dbfs);
        self.updates += 1;
        let warm_up = 1.0 / self.updates as f32;
        let rate = if power > self.power { rise } else { fall };
        self.power += rate.max(warm_up) * (power - self.power);
    }

    /// The reference level, in dBFS; [`SILENCE_DBFS`] before the first update.
    pub fn reference_dbfs(&self) -> f32 {
        dbfs_from_power(self.power)
    }
}

impl Default for LevelTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// What [`Agc::update`] returns for one analysis frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgcOutput {
    /// Each band relative to its own long-term level, 0 to 1.
    pub bands: [f32; BAND_COUNT],
    /// The long-term level each band is judged against, in dBFS (never below the floor).
    pub band_reference_dbfs: [f32; BAND_COUNT],
    /// The gain that would bring the whole signal's long-term level to
    /// [`DspConfig::agc_nominal_dbfs`], in dB. For debugging: it is shown, not applied.
    pub gain_db: f32,
}

pub struct Agc {
    bands: [LevelTracker; BAND_COUNT],
    global: LevelTracker,
    rise: f32,
    fall: f32,
    span_db: f32,
    min_reference_dbfs: f32,
    reference_level: f32,
    nominal_dbfs: f32,
}

/// Fraction of the distance covered per frame by a first-order filter with time constant
/// `tau_s`, for frames `period_s` apart.
fn rate_per_frame(period_s: f32, tau_s: f32) -> f32 {
    1.0 - (-period_s / tau_s).exp()
}

impl Agc {
    /// `frame_period_s` is the time between analysis frames (hop over sample rate).
    pub fn new(config: &DspConfig, frame_period_s: f32) -> Self {
        Self {
            bands: [LevelTracker::new(); BAND_COUNT],
            global: LevelTracker::new(),
            rise: rate_per_frame(frame_period_s, config.agc_rise_s),
            fall: rate_per_frame(frame_period_s, config.agc_fall_s),
            span_db: config.agc_span_db,
            min_reference_dbfs: config.agc_min_reference_dbfs,
            reference_level: config.agc_reference_level,
            nominal_dbfs: config.agc_nominal_dbfs,
        }
    }

    /// A level against a reference, 0 to 1: the reference itself reads
    /// [`DspConfig::agc_reference_level`], and every `agc_span_db` of difference moves the
    /// result by 1. The reference is never taken below the noise floor, so quiet noise is not
    /// amplified into something visible.
    fn relative(&self, level_dbfs: f32, reference_dbfs: f32) -> f32 {
        let reference = reference_dbfs.max(self.min_reference_dbfs);
        (self.reference_level + (level_dbfs - reference) / self.span_db).clamp(0.0, 1.0)
    }

    /// Learns from a frame with signal. `band_dbfs` are the band levels and `rms_dbfs` the
    /// level of the whole window.
    pub fn update(&mut self, band_dbfs: &[f32; BAND_COUNT], rms_dbfs: f32) -> AgcOutput {
        for (tracker, &level) in self.bands.iter_mut().zip(band_dbfs) {
            tracker.update(level, self.rise, self.fall);
        }
        self.global.update(rms_dbfs, self.rise, self.fall);
        let band_reference_dbfs = self.reference_floored();
        AgcOutput {
            bands: std::array::from_fn(|b| self.relative(band_dbfs[b], band_reference_dbfs[b])),
            band_reference_dbfs,
            gain_db: self.gain_db(),
        }
    }

    /// The output for a silent frame: nothing is learned and every band reads 0 (the noise
    /// gate: silence must stay visually silent).
    pub fn silent(&self) -> AgcOutput {
        AgcOutput {
            bands: [0.0; BAND_COUNT],
            band_reference_dbfs: self.reference_floored(),
            gain_db: self.gain_db(),
        }
    }

    fn reference_floored(&self) -> [f32; BAND_COUNT] {
        std::array::from_fn(|b| self.bands[b].reference_dbfs().max(self.min_reference_dbfs))
    }

    fn gain_db(&self) -> f32 {
        self.nominal_dbfs - self.global.reference_dbfs().max(self.min_reference_dbfs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 ms frames, so rates are easy to reason about.
    const PERIOD_S: f32 = 0.01;

    fn config() -> DspConfig {
        DspConfig::default()
    }

    fn agc() -> Agc {
        Agc::new(&config(), PERIOD_S)
    }

    fn level_of(b: usize, db: f32) -> [f32; BAND_COUNT] {
        let mut levels = [SILENCE_DBFS; BAND_COUNT];
        levels[b] = db;
        levels
    }

    #[test]
    fn the_first_level_becomes_the_reference_and_reads_as_typical() {
        let mut agc = agc();
        let out = agc.update(&level_of(1, -30.0), -20.0);
        assert!((out.band_reference_dbfs[1] - -30.0).abs() < 1e-3);
        assert!((out.bands[1] - config().agc_reference_level).abs() < 1e-6);
    }

    #[test]
    fn a_steady_level_reads_as_typical_however_loud_it_is() {
        for db in [-50.0, -30.0, -6.0] {
            let mut agc = agc();
            let mut out = agc.update(&level_of(0, db), db);
            for _ in 0..5_000 {
                out = agc.update(&level_of(0, db), db);
            }
            assert!(
                (out.bands[0] - 0.5).abs() < 1e-3,
                "{db} dBFS read {}",
                out.bands[0]
            );
        }
    }

    #[test]
    fn the_reference_moves_slowly_up_and_slower_down() {
        let c = config();
        // Settle at -40 dB, then jump to -20 dB for one rise time constant.
        let mut up = agc();
        for _ in 0..(5.0 * c.agc_rise_s / PERIOD_S) as usize {
            up.update(&level_of(2, -40.0), -40.0);
        }
        let steps = (c.agc_rise_s / PERIOD_S) as usize;
        let mut out = up.update(&level_of(2, -20.0), -20.0);
        for _ in 1..steps {
            out = up.update(&level_of(2, -20.0), -20.0);
        }
        // Power moved 63% of the way from 1e-4 to 1e-2, which is -22.0 dB.
        assert!(
            (out.band_reference_dbfs[2] - -22.0).abs() < 0.4,
            "{}",
            out.band_reference_dbfs[2]
        );

        // Settle at -20 dB, then drop to -40 dB for one fall time constant.
        let mut down = agc();
        for _ in 0..(5.0 * c.agc_fall_s / PERIOD_S) as usize {
            down.update(&level_of(2, -20.0), -20.0);
        }
        let steps = (c.agc_fall_s / PERIOD_S) as usize;
        let mut out = down.update(&level_of(2, -40.0), -40.0);
        for _ in 1..steps {
            out = down.update(&level_of(2, -40.0), -40.0);
        }
        // Power fell 63% of the way from 1e-2 to 1e-4, which is -24.3 dB.
        assert!(
            (out.band_reference_dbfs[2] - -24.3).abs() < 0.5,
            "{}",
            out.band_reference_dbfs[2]
        );
    }

    #[test]
    fn levels_map_around_the_reference_and_clamp() {
        let c = config();
        let mut agc = agc();
        for _ in 0..1_000 {
            agc.update(&level_of(3, -30.0), -30.0);
        }
        let half = c.agc_span_db / 2.0;
        let reference = agc.bands[3].reference_dbfs();
        assert!((reference - -30.0).abs() < 1e-3);
        // The reference reads the configured level (0.5), half a span above it reads 1.
        assert!((agc.relative(-30.0, reference) - c.agc_reference_level).abs() < 1e-3);
        assert!((agc.relative(-30.0 + half, reference) - 1.0).abs() < 1e-3);
        assert_eq!(agc.relative(-30.0 + 3.0 * half, reference), 1.0);
        assert!(agc.relative(-30.0 - half, reference).abs() < 1e-3);
        assert_eq!(agc.relative(-120.0, reference), 0.0);
        // A little above the reference reads proportionally above 0.5.
        let six_db = agc.relative(-30.0 + 6.0, reference);
        assert!(
            (six_db - (0.5 + 6.0 / c.agc_span_db)).abs() < 1e-3,
            "{six_db}"
        );
    }

    #[test]
    fn quiet_levels_are_never_amplified_past_the_floor() {
        let c = config();
        let mut agc = agc();
        // A band that sits below the noise floor for a long time stays below "typical",
        // because the reference is held at the floor instead of following it down.
        let quiet = c.agc_min_reference_dbfs - 5.0;
        let mut out = agc.update(&level_of(4, quiet), -20.0);
        for _ in 0..10_000 {
            out = agc.update(&level_of(4, quiet), -20.0);
        }
        assert_eq!(out.band_reference_dbfs[4], c.agc_min_reference_dbfs);
        let expected = c.agc_reference_level - 5.0 / c.agc_span_db;
        assert!((out.bands[4] - expected).abs() < 1e-3, "{}", out.bands[4]);

        // Well below the floor it reads 0, not "typical".
        let mut deep = Agc::new(&c, PERIOD_S);
        let mut out = deep.update(&level_of(4, -90.0), -20.0);
        for _ in 0..10_000 {
            out = deep.update(&level_of(4, -90.0), -20.0);
        }
        assert_eq!(out.bands[4], 0.0);
    }

    #[test]
    fn a_silent_frame_learns_nothing_and_reads_zero() {
        let mut agc = agc();
        for _ in 0..1_000 {
            agc.update(&level_of(1, -30.0), -20.0);
        }
        let before = agc.bands;
        let out = agc.silent();
        assert_eq!(out.bands, [0.0; BAND_COUNT]);
        assert_eq!(agc.bands, before);
    }

    #[test]
    fn the_gain_brings_the_long_term_level_to_the_nominal_level() {
        let c = config();
        let mut agc = agc();
        let mut out = agc.update(&level_of(0, -30.0), -35.0);
        for _ in 0..5_000 {
            out = agc.update(&level_of(0, -30.0), -35.0);
        }
        assert!(
            (out.gain_db - (c.agc_nominal_dbfs - -35.0)).abs() < 1e-2,
            "{}",
            out.gain_db
        );
        // Quiet input is boosted at most up to the noise floor.
        let mut quiet = Agc::new(&c, PERIOD_S);
        for _ in 0..5_000 {
            quiet.update(&level_of(0, -90.0), -90.0);
        }
        let boost = quiet.silent().gain_db;
        assert!(
            (boost - (c.agc_nominal_dbfs - c.agc_min_reference_dbfs)).abs() < 1e-3,
            "{boost}"
        );
    }
}
