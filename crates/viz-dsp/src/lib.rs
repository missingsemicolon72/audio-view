//! Pure DSP for AudioView (CLAUDE.md §6): no OS dependencies, no wall clock, no global state,
//! and buffers allocated once (G13, §8.2). The same input always gives the same output.
//!
//! M1 provides a streaming short-time Fourier transform (Hann window, §6.1) that turns mono
//! samples into a signal level, 6 band levels and a 64-bin log-spaced spectrum. Normalization
//! by AGC (§6.2) arrives in M2; until then levels map to 0 to 1 over a fixed dB range set in
//! [`DspConfig`].

mod analyzer;
mod config;
mod level;

pub use analyzer::{Analysis, Analyzer};
pub use config::{ConfigError, DspConfig, MIN_FFT_SIZE};
pub use level::{SILENCE_DBFS, downmix, normalize_db, to_dbfs};
