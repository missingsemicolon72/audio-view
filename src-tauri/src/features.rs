//! M1: runs the audio engine (ADR 003) and streams its FeatureFrames to the overlay page as
//! JSON over a Tauri `Channel` (ADR 002).
//!
//! The page starts the stream with the `start_feature_stream` command. A forwarder thread
//! serializes each frame and sends it; if the page goes away (reload or close), sending fails,
//! the forwarder ends, and the engine stops itself because nobody reads its frames.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use serde_json::{Value, json};
use tauri::ipc::{Channel, InvokeResponseBody};
use viz_engine::{Engine, EngineConfig, EngineStats};

#[derive(Debug, Default)]
struct Counts {
    /// Frames sent to the page.
    forwarded: AtomicU64,
    /// Sends that failed; the forwarder stops at the first one.
    send_errors: AtomicU64,
}

/// The running engine, if any, and what the forwarder has done.
#[derive(Default)]
pub struct FeatureStream {
    engine: Mutex<Option<Engine>>,
    counts: Arc<Counts>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FeatureStream {
    /// Starts capturing the system mix and sending frames to `channel`. A second call (the
    /// page was reloaded) stops the old engine first.
    pub fn start(&self, channel: Channel<InvokeResponseBody>) -> Result<(), String> {
        let mut slot = lock(&self.engine);
        if let Some(old) = slot.take() {
            old.stop();
        }
        let (engine, frames) = Engine::start(EngineConfig::default())
            .map_err(|e| format!("could not start the audio engine: {e}"))?;
        let counts = Arc::clone(&self.counts);
        thread::Builder::new()
            .name("feature-ipc".to_owned())
            .spawn(move || {
                // Ends when the engine stops (its sender is dropped) or the page is gone.
                for frame in frames {
                    let body = match serde_json::to_string(&frame) {
                        Ok(text) => InvokeResponseBody::Json(text),
                        Err(error) => {
                            eprintln!("feature stream: could not serialize a frame: {error}");
                            continue;
                        }
                    };
                    if let Err(error) = channel.send(body) {
                        counts.send_errors.fetch_add(1, Ordering::Relaxed);
                        eprintln!("feature stream: page stopped listening: {error}");
                        break;
                    }
                    counts.forwarded.fetch_add(1, Ordering::Relaxed);
                }
            })
            .map_err(|e| format!("could not start the frame forwarder: {e}"))?;
        *slot = Some(engine);
        println!("feature stream started (system mix)");
        Ok(())
    }

    /// Stops the engine, if one is running. The forwarder ends on its own.
    pub fn stop(&self) {
        if let Some(engine) = lock(&self.engine).take() {
            engine.stop();
        }
    }

    /// Counters for the run report.
    pub fn report(&self) -> Value {
        let engine = lock(&self.engine).as_ref().map(Engine::stats);
        json!({
            "running": engine.is_some(),
            "forwarded": self.counts.forwarded.load(Ordering::Relaxed),
            "send_errors": self.counts.send_errors.load(Ordering::Relaxed),
            "engine": engine.as_ref().map(stats_json),
        })
    }
}

fn stats_json(s: &EngineStats) -> Value {
    json!({
        "packets": s.packets,
        "dropped_packets": s.dropped_packets,
        "frames": s.frames,
        "gap_frames": s.gap_frames,
        "dropped_frames": s.dropped_frames,
        "restarts": s.restarts,
        "capture_errors": s.capture_errors,
        "last_error": s.last_error,
        "latency_ms": s.latency.map(|l| json!({
            "samples": l.samples,
            "p50": l.p50_ms,
            "p95": l.p95_ms,
            "max": l.max_ms,
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use viz_engine::LatencySummary;

    #[test]
    fn a_stopped_stream_reports_zeros() {
        let stream = FeatureStream::default();
        stream.stop();
        let report = stream.report();
        assert_eq!(report["running"], false);
        assert_eq!(report["forwarded"], 0);
        assert!(report["engine"].is_null());
    }

    #[test]
    fn engine_stats_keep_every_counter() {
        let stats = EngineStats {
            packets: 1,
            dropped_packets: 2,
            frames: 3,
            gap_frames: 4,
            dropped_frames: 5,
            restarts: 6,
            capture_errors: 7,
            last_error: Some("gone".to_owned()),
            latency: Some(LatencySummary {
                samples: 8,
                p50_ms: 1.5,
                p95_ms: 2.5,
                max_ms: 3.5,
            }),
        };
        let v = stats_json(&stats);
        let counters = [
            "packets",
            "dropped_packets",
            "frames",
            "gap_frames",
            "dropped_frames",
            "restarts",
            "capture_errors",
        ];
        for (i, key) in counters.into_iter().enumerate() {
            assert_eq!(v[key], i as u64 + 1, "{key}");
        }
        assert_eq!(v["last_error"], "gone");
        assert_eq!(v["latency_ms"]["p95"], 2.5);
    }
}
