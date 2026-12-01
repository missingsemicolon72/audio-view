//! Counters the engine threads update and anyone can read, without locks on the hot paths.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// How many recent latency measurements are kept for the percentiles.
const LATENCY_HISTORY: usize = 512;

/// A snapshot of the engine's counters.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineStats {
    /// Packets queued from the capture thread.
    pub packets: u64,
    /// Packets dropped because the ring was full (analysis fell behind).
    pub dropped_packets: u64,
    /// Frames handed to the consumer.
    pub frames: u64,
    /// Of those, silent frames filled in while no audio arrived.
    pub gap_frames: u64,
    /// Frames dropped because the consumer was not keeping up.
    pub dropped_frames: u64,
    /// Capture reopened because the default output device changed.
    pub restarts: u64,
    /// Capture ended with an error (for example the device disappeared) and was retried.
    pub capture_errors: u64,
    pub last_error: Option<String>,
    /// Time from a packet's arrival to the frame built from it, over recent audio frames.
    pub latency: Option<LatencySummary>,
}

/// Percentiles of recent latencies, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatencySummary {
    pub samples: usize,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub max_ms: f32,
}

#[derive(Debug, Default)]
pub(crate) struct Counters {
    pub packets: AtomicU64,
    pub dropped_packets: AtomicU64,
    pub frames: AtomicU64,
    pub gap_frames: AtomicU64,
    pub dropped_frames: AtomicU64,
    pub restarts: AtomicU64,
    pub capture_errors: AtomicU64,
    /// Written by the capture thread outside the packet callback, so the lock never touches
    /// the real-time path.
    pub last_error: Mutex<Option<String>>,
    pub latency: LatencyRing,
}

/// The last `LATENCY_HISTORY` latencies as f32 bits; written only by the analysis thread.
#[derive(Debug)]
pub(crate) struct LatencyRing {
    values: [AtomicU32; LATENCY_HISTORY],
    written: AtomicUsize,
}

impl Default for LatencyRing {
    fn default() -> Self {
        Self {
            values: std::array::from_fn(|_| AtomicU32::new(0)),
            written: AtomicUsize::new(0),
        }
    }
}

impl LatencyRing {
    pub fn record(&self, ms: f32) {
        let i = self.written.fetch_add(1, Ordering::Relaxed);
        self.values[i % LATENCY_HISTORY].store(ms.to_bits(), Ordering::Relaxed);
    }

    fn summary(&self) -> Option<LatencySummary> {
        let n = self.written.load(Ordering::Relaxed).min(LATENCY_HISTORY);
        if n == 0 {
            return None;
        }
        let mut v: Vec<f32> = self.values[..n]
            .iter()
            .map(|x| f32::from_bits(x.load(Ordering::Relaxed)))
            .collect();
        v.sort_by(f32::total_cmp);
        let at = |p: f64| v[((p * n as f64).ceil() as usize).clamp(1, n) - 1];
        Some(LatencySummary {
            samples: n,
            p50_ms: at(0.5),
            p95_ms: at(0.95),
            max_ms: v[n - 1],
        })
    }
}

impl Counters {
    pub fn snapshot(&self) -> EngineStats {
        let get = |c: &AtomicU64| c.load(Ordering::Relaxed);
        EngineStats {
            packets: get(&self.packets),
            dropped_packets: get(&self.dropped_packets),
            frames: get(&self.frames),
            gap_frames: get(&self.gap_frames),
            dropped_frames: get(&self.dropped_frames),
            restarts: get(&self.restarts),
            capture_errors: get(&self.capture_errors),
            last_error: self
                .last_error
                .lock()
                .map(|e| e.clone())
                .unwrap_or_else(|p| p.into_inner().clone()),
            latency: self.latency.summary(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_percentiles_use_the_recent_window() {
        let ring = LatencyRing::default();
        assert_eq!(ring.summary(), None);
        for ms in 1..=100 {
            ring.record(ms as f32);
        }
        let s = ring.summary().unwrap();
        assert_eq!(
            (s.samples, s.p50_ms, s.p95_ms, s.max_ms),
            (100, 50.0, 95.0, 100.0)
        );
        for _ in 0..LATENCY_HISTORY {
            ring.record(7.0);
        }
        let s = ring.summary().unwrap();
        assert_eq!((s.samples, s.p50_ms, s.max_ms), (LATENCY_HISTORY, 7.0, 7.0));
    }
}
