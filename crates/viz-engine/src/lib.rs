//! AudioView engine (CLAUDE.md §4.2): capture thread, lock-free packet ring, analysis thread,
//! and a bounded stream of [`FeatureFrame`](viz_features::FeatureFrame)s for the app.
//!
//! - [`Engine`] owns the threads, follows the default output device, and recovers from
//!   capture errors by reopening.
//! - [`Pipeline`] is the analysis side on its own, driven by an explicit clock, so it can be
//!   tested without audio hardware.

mod engine;
mod pipeline;
mod stats;

pub use engine::{Engine, EngineConfig, EngineError};
pub use pipeline::{FrameOrigin, Pipeline, PipelineConfig};
pub use stats::{EngineStats, LatencySummary};
