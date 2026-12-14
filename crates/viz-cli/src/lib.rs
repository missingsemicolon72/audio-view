//! AudioView command line support (CLAUDE.md §10, §11): WAV files, synthetic presets, offline
//! analysis through the same pipeline the app uses, and golden summaries for regression tests.
//!
//! Audio is read from files the user names and only features are written (G1): no PCM goes
//! to disk except the deterministic synthetic signals of `synth`, and nothing touches the
//! network (G5).

pub mod analyze;
pub mod decode;
pub mod golden;
pub mod presets;
pub mod wav;
