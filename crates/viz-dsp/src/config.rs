//! Every tunable of the analyzer, with units and a default (G10). When a value changes, log the
//! reason in `docs/tuning-log.md`.

/// Settings for [`crate::Analyzer`].
#[derive(Debug, Clone, PartialEq)]
pub struct DspConfig {
    /// Input sample rate, in Hz.
    pub sample_rate_hz: f32,
    /// STFT window length, in samples (§6.1).
    pub fft_size: usize,
    /// Samples between analysis frames (§6.1: 512 at 48 kHz gives about 94 frames per second).
    pub hop_size: usize,
    /// Lowest frequency of the log-spaced spectrum, in Hz.
    pub spectrum_min_hz: f32,
    /// Highest frequency of the log-spaced spectrum, in Hz.
    pub spectrum_max_hz: f32,
    /// Spectrum levels at or below this map to 0, in dBFS. The spectrum keeps this fixed range;
    /// only the bands use the AGC (the spectrum's AGC comes with the bar visual, M6).
    pub display_floor_dbfs: f32,
    /// Spectrum levels at or above this map to 1, in dBFS.
    pub display_ceiling_dbfs: f32,
    /// Below this RMS level the input counts as silent and every band and bin is 0, in dBFS
    /// (§6.2 noise gate starting point). Silence must stay visually silent.
    pub silence_floor_dbfs: f32,
    /// Time constant of the long-term level while the level is rising above it, in seconds
    /// (§6.2: about 10 to 20). Slow, so a drop reads bigger than the build-up before it.
    pub agc_rise_s: f32,
    /// Time constant while the level is below it, in seconds. Slower still, so a quiet part
    /// reads as quiet instead of being brought back up at once.
    pub agc_fall_s: f32,
    /// Difference from the long-term level that moves a band across its whole 0 to 1 range, in
    /// dB. Smaller means more contrast: with 24, a kick 6 dB above typical reads 0.75.
    pub agc_span_db: f32,
    /// Where the long-term level itself reads, 0 to 1 (0.5 leaves room above and below).
    pub agc_reference_level: f32,
    /// The long-term level is never taken below this, in dBFS: quieter input is not amplified,
    /// so noise does not become visible (§6.2 noise gate).
    pub agc_min_reference_dbfs: f32,
    /// The level that `agc_gain_db` brings the whole signal's long-term level to, in dBFS.
    /// For the debug readout only.
    pub agc_nominal_dbfs: f32,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 48_000.0,
            fft_size: 2048,
            hop_size: 512,
            spectrum_min_hz: 25.0,
            spectrum_max_hz: 16_000.0,
            display_floor_dbfs: -70.0,
            display_ceiling_dbfs: -10.0,
            silence_floor_dbfs: -60.0,
            agc_rise_s: 10.0,
            agc_fall_s: 20.0,
            agc_span_db: 24.0,
            agc_reference_level: 0.5,
            agc_min_reference_dbfs: -60.0,
            agc_nominal_dbfs: -20.0,
        }
    }
}

/// Smallest supported FFT size, in samples; smaller windows cannot resolve the sub band.
pub const MIN_FFT_SIZE: usize = 256;

/// Why a [`DspConfig`] cannot be used.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("invalid DspConfig: {0}")]
pub struct ConfigError(pub &'static str);

impl DspConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        let nyquist = self.sample_rate_hz / 2.0;
        let checks = [
            (
                self.sample_rate_hz.is_finite() && self.sample_rate_hz > 0.0,
                "sample_rate_hz must be positive",
            ),
            (
                self.fft_size >= MIN_FFT_SIZE,
                "fft_size is below MIN_FFT_SIZE",
            ),
            (
                self.hop_size >= 1 && self.hop_size <= self.fft_size,
                "hop_size must be between 1 and fft_size",
            ),
            (
                self.spectrum_min_hz > 0.0 && self.spectrum_min_hz < self.spectrum_max_hz,
                "spectrum_min_hz must be positive and below spectrum_max_hz",
            ),
            (
                self.spectrum_max_hz <= nyquist,
                "spectrum_max_hz is above the Nyquist frequency",
            ),
            (
                viz_features::BAND_EDGES_HZ
                    .last()
                    .is_some_and(|&top| top <= nyquist),
                "the top band edge is above the Nyquist frequency",
            ),
            (
                self.display_floor_dbfs.is_finite()
                    && self.display_floor_dbfs < self.display_ceiling_dbfs,
                "display_floor_dbfs must be below display_ceiling_dbfs",
            ),
            (
                self.silence_floor_dbfs.is_finite(),
                "silence_floor_dbfs must be finite",
            ),
            (
                self.agc_rise_s.is_finite()
                    && self.agc_rise_s > 0.0
                    && self.agc_fall_s.is_finite()
                    && self.agc_fall_s > 0.0,
                "agc_rise_s and agc_fall_s must be positive",
            ),
            (
                self.agc_span_db.is_finite() && self.agc_span_db > 0.0,
                "agc_span_db must be positive",
            ),
            (
                self.agc_reference_level > 0.0 && self.agc_reference_level < 1.0,
                "agc_reference_level must be between 0 and 1",
            ),
            (
                self.agc_min_reference_dbfs.is_finite() && self.agc_nominal_dbfs.is_finite(),
                "agc_min_reference_dbfs and agc_nominal_dbfs must be finite",
            ),
        ];
        match checks.iter().find(|(ok, _)| !ok) {
            Some((_, message)) => Err(ConfigError(message)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_match_section_6_1() {
        let c = DspConfig::default();
        assert_eq!(c.validate(), Ok(()));
        assert_eq!((c.fft_size, c.hop_size), (2048, 512));
    }

    #[test]
    fn rejects_inconsistent_settings() {
        let bad = |change: fn(&mut DspConfig)| {
            let mut c = DspConfig::default();
            change(&mut c);
            c.validate().is_err()
        };
        assert!(bad(|c| c.sample_rate_hz = 0.0));
        assert!(bad(|c| c.sample_rate_hz = f32::NAN));
        assert!(bad(|c| c.fft_size = 128));
        assert!(bad(|c| c.hop_size = 0));
        assert!(bad(|c| c.hop_size = 4096));
        assert!(bad(|c| c.spectrum_min_hz = 0.0));
        assert!(bad(|c| c.spectrum_max_hz = 20.0));
        assert!(bad(|c| c.spectrum_max_hz = 30_000.0));
        assert!(bad(|c| c.sample_rate_hz = 32_000.0)); // top band edge 20 kHz > 16 kHz Nyquist
        assert!(bad(|c| c.display_floor_dbfs = 0.0));
        assert!(bad(|c| c.silence_floor_dbfs = f32::INFINITY));
        assert!(bad(|c| c.agc_rise_s = 0.0));
        assert!(bad(|c| c.agc_fall_s = f32::NAN));
        assert!(bad(|c| c.agc_span_db = 0.0));
        assert!(bad(|c| c.agc_reference_level = 1.0));
        assert!(bad(|c| c.agc_reference_level = 0.0));
        assert!(bad(|c| c.agc_min_reference_dbfs = f32::NEG_INFINITY));
        assert!(bad(|c| c.agc_nominal_dbfs = f32::NAN));
    }

    #[test]
    fn the_agc_follows_section_6_2() {
        let c = DspConfig::default();
        assert!(
            (10.0..=20.0).contains(&c.agc_rise_s),
            "§6.2: about 10 to 20 s"
        );
        assert!((10.0..=20.0).contains(&c.agc_fall_s));
        assert!(c.agc_fall_s >= c.agc_rise_s, "falls slower than it rises");
        assert_eq!(
            c.agc_min_reference_dbfs, c.silence_floor_dbfs,
            "floor of -60 dBFS"
        );
    }
}
