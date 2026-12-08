//! Pure DSP for AudioView (CLAUDE.md §6): no OS dependencies, no wall clock, no global state,
//! and buffers allocated once (G13, §8.2). The same input always gives the same output.
//!
//! A streaming short-time Fourier transform (Hann window, §6.1) turns mono samples into a signal
//! level, 6 band levels and a 64-bin log-spaced spectrum. The bands are judged against their own
//! long-term level by an AGC with a noise gate (§6.2, M2); the spectrum keeps a fixed dB range
//! set in [`DspConfig`]. Onsets (kick, snare, hat) come from the spectral flux of each band
//! (§6.3). [`synth`] makes deterministic test signals and [`scenes`] puts them together with
//! the true times of their hits.

mod agc;
mod analyzer;
mod config;
mod level;
mod onset;
pub mod scenes;
pub mod synth;

pub use analyzer::{Analysis, Analyzer};
pub use config::{ConfigError, DspConfig, MIN_FFT_SIZE};
pub use level::{SILENCE_DBFS, downmix, normalize_db, to_dbfs};
pub use viz_features::Onset;
