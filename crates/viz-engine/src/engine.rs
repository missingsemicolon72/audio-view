//! The engine's threads (§4.2): a capture thread writes packets into a lock-free ring, an
//! analysis thread turns them into FeatureFrames and hands them to the consumer through a
//! bounded channel. Every queue drops rather than blocks when it is full.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TrySendError, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use viz_capture::{
    CHANNELS, CaptureControl, CaptureEnd, DefaultDeviceWatcher, PacketReader, PacketWriter,
    SAMPLE_RATE_HZ, Source, packet_ring, run_capture,
};
use viz_dsp::ConfigError;
use viz_features::FeatureFrame;

use crate::pipeline::{FrameOrigin, Pipeline, PipelineConfig};
use crate::stats::{Counters, EngineStats};

/// Settings for [`Engine`]. Defaults follow CLAUDE.md §4.2 and spike S2.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineConfig {
    pub source: Source,
    pub pipeline: PipelineConfig,
    /// Sample ring size in seconds of mono audio (it also caps the size of one packet).
    pub ring_seconds: f64,
    /// Packets that can wait in the ring.
    pub ring_packets: usize,
    /// How often the analysis thread wakes to read the ring, in milliseconds.
    pub poll_ms: u64,
    /// Frames that can wait for the consumer before new ones are dropped.
    pub output_capacity: usize,
    /// Wait after a capture error before reopening, in milliseconds.
    pub retry_ms: u64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            source: Source::SystemMix,
            pipeline: PipelineConfig::default(),
            ring_seconds: 1.0,
            ring_packets: 512,
            poll_ms: 4,
            output_capacity: 8,
            retry_ms: 1000,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("could not start an engine thread: {0}")]
    Thread(#[from] std::io::Error),
}

/// State shared by the engine threads and the owner.
struct Shared {
    /// Zero point of every time the engine reports (`FeatureFrame::t`), monotonic.
    clock: Instant,
    capture: CaptureControl,
    stop_analysis: AtomicBool,
    counters: Counters,
}

impl Shared {
    fn now_s(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }
}

/// A running engine. Dropping it stops both threads.
pub struct Engine {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Engine {
    /// Starts capturing and analysing. Frames arrive on the returned receiver at about
    /// `frame_rate_hz`, also during silence. If the receiver is dropped, the engine stops.
    pub fn start(config: EngineConfig) -> Result<(Self, Receiver<FeatureFrame>), EngineError> {
        if config.pipeline.dsp.sample_rate_hz != SAMPLE_RATE_HZ as f32 {
            return Err(
                ConfigError("dsp.sample_rate_hz must match the capture rate (48 kHz)").into(),
            );
        }
        let ring_ok = config.ring_seconds.is_finite() && config.ring_seconds > 0.0;
        if !ring_ok || config.ring_packets == 0 || config.output_capacity == 0 {
            return Err(ConfigError("ring and output sizes must be positive").into());
        }
        let pipeline = Pipeline::new(config.pipeline.clone())?;
        let ring_samples = (config.ring_seconds * f64::from(SAMPLE_RATE_HZ)) as usize;
        let (writer, reader) = packet_ring(ring_samples, config.ring_packets);
        let (tx, rx) = sync_channel(config.output_capacity);
        let shared = Arc::new(Shared {
            clock: Instant::now(),
            capture: CaptureControl::default(),
            stop_analysis: AtomicBool::new(false),
            counters: Counters::default(),
        });

        let mut engine = Self {
            shared: Arc::clone(&shared),
            threads: Vec::new(),
        };
        let capture_shared = Arc::clone(&shared);
        let retry = Duration::from_millis(config.retry_ms);
        engine.threads.push(
            thread::Builder::new()
                .name("viz-capture".to_owned())
                .spawn(move || capture_thread(config.source, writer, &capture_shared, retry))?,
        );
        let poll = Duration::from_millis(config.poll_ms);
        engine.threads.push(
            thread::Builder::new()
                .name("viz-analysis".to_owned())
                .spawn(move || analysis_thread(pipeline, reader, &tx, &shared, poll))?,
        );
        Ok((engine, rx))
    }

    pub fn stats(&self) -> EngineStats {
        self.shared.counters.snapshot()
    }

    /// Stops both threads, waits for them, and returns the final counters.
    pub fn stop(mut self) -> EngineStats {
        self.shutdown();
        self.stats()
    }

    fn shutdown(&mut self) {
        self.shared.capture.stop.store(true, Ordering::Relaxed);
        self.shared.stop_analysis.store(true, Ordering::Relaxed);
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Sleeps for `duration` in short steps, returning early once the capture is told to stop or
/// a new default device appears (no point waiting out the retry then).
fn wait_before_retry(duration: Duration, control: &CaptureControl) {
    const STEP: Duration = Duration::from_millis(20);
    let end = Instant::now() + duration;
    while !control.stop.load(Ordering::Relaxed)
        && !control.restart.load(Ordering::Relaxed)
        && Instant::now() < end
    {
        thread::sleep(STEP.min(end.saturating_duration_since(Instant::now())));
    }
}

fn capture_thread(source: Source, mut writer: PacketWriter, shared: &Arc<Shared>, retry: Duration) {
    // Follow the default output device for system-mix capture (§5). Without the watcher the
    // capture still works; it just stays on the device it opened.
    let _watcher = match source {
        Source::SystemMix => {
            let restart = Arc::clone(shared);
            match DefaultDeviceWatcher::new(move || {
                restart.capture.restart.store(true, Ordering::Relaxed);
            }) {
                Ok(watcher) => Some(watcher),
                Err(error) => {
                    record_error(shared, &error.to_string());
                    None
                }
            }
        }
        Source::Application { .. } => None,
    };

    let counters = &shared.counters;
    while !shared.capture.stop.load(Ordering::Relaxed) {
        // The packet callback: one clock read, a lock-free write, two atomic adds (G9).
        let result = run_capture(source, &shared.capture, |packet| {
            let queued = writer.write(packet.samples, CHANNELS, shared.now_s());
            let counter = if queued {
                &counters.packets
            } else {
                &counters.dropped_packets
            };
            counter.fetch_add(1, Ordering::Relaxed);
        });
        match result {
            Ok(CaptureEnd::Stopped) => break,
            Ok(CaptureEnd::RestartRequested) => {
                counters.restarts.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => {
                counters.capture_errors.fetch_add(1, Ordering::Relaxed);
                record_error(shared, &error.to_string());
                wait_before_retry(retry, &shared.capture);
            }
        }
    }
}

fn record_error(shared: &Shared, message: &str) {
    let mut last = shared
        .counters
        .last_error
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *last = Some(message.to_owned());
}

fn analysis_thread(
    mut pipeline: Pipeline,
    mut reader: PacketReader,
    tx: &std::sync::mpsc::SyncSender<FeatureFrame>,
    shared: &Shared,
    poll: Duration,
) {
    let counters = &shared.counters;
    let mut send = |frame: FeatureFrame, origin: FrameOrigin| {
        match origin {
            FrameOrigin::Audio => {
                let latency_ms = (shared.now_s() - frame.t) * 1000.0;
                counters.latency.record(latency_ms as f32);
            }
            FrameOrigin::Gap => {
                counters.gap_frames.fetch_add(1, Ordering::Relaxed);
            }
        }
        match tx.try_send(frame) {
            Ok(()) => {
                counters.frames.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Full(_)) => {
                counters.dropped_frames.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => {
                // Nobody is listening any more: stop the whole engine.
                shared.capture.stop.store(true, Ordering::Relaxed);
                shared.stop_analysis.store(true, Ordering::Relaxed);
            }
        }
    };
    while !shared.stop_analysis.load(Ordering::Relaxed) {
        reader.drain(|pieces, arrival_s| pipeline.push_packet(pieces, arrival_s, &mut send));
        pipeline.idle(shared.now_s(), &mut send);
        thread::sleep(poll);
    }
}
