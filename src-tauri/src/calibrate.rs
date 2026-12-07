//! Calibration mode (`--calibrate`, M1 task 8): plays the click track (a low thump once a
//! second, `viz_capture::ClickConfig`) on the default output device while the overlay glows on
//! it through the normal loopback path. The owner drags the visual-delay slider until the glow
//! and the thump land together, which is a far clearer reference than music.
//!
//! The sound is audible, so every run needs a warning one message ahead. It is played in
//! shared mode only and never changes volume, mute or the device choice (G3).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use viz_capture::{ClickConfig, play_click_track};

/// Wait before reopening the output after an error (for example a device change), seconds.
const RETRY_SECONDS: u64 = 1;

#[derive(Default)]
struct Counters {
    /// Times playback was (re)started.
    starts: AtomicU64,
    errors: AtomicU64,
    last_error: Mutex<Option<String>>,
}

/// The click track playing on its own thread.
pub struct ClickPlayer {
    config: ClickConfig,
    stop: Arc<AtomicBool>,
    counters: Arc<Counters>,
    handle: Option<JoinHandle<()>>,
}

fn sleep_unless_stopped(duration: Duration, stop: &AtomicBool) {
    const STEP: Duration = Duration::from_millis(50);
    let end = Instant::now() + duration;
    while !stop.load(Ordering::Relaxed) && Instant::now() < end {
        thread::sleep(STEP.min(end.saturating_duration_since(Instant::now())));
    }
}

impl ClickPlayer {
    /// Starts playing at the given peak amplitude (linear, validated by `ClickConfig`).
    pub fn start(amplitude: f32) -> Result<Self, String> {
        let config = ClickConfig {
            amplitude,
            ..ClickConfig::default()
        };
        config.validate().map_err(str::to_owned)?;
        let stop = Arc::new(AtomicBool::new(false));
        let counters = Arc::new(Counters::default());
        let (thread_config, thread_stop, thread_counters) =
            (config.clone(), Arc::clone(&stop), Arc::clone(&counters));
        let handle = thread::Builder::new()
            .name("click-track".to_owned())
            .spawn(move || {
                while !thread_stop.load(Ordering::Relaxed) {
                    thread_counters.starts.fetch_add(1, Ordering::Relaxed);
                    match play_click_track(&thread_config, &thread_stop) {
                        Ok(()) => break,
                        Err(error) => {
                            eprintln!("click track: {error}");
                            thread_counters.errors.fetch_add(1, Ordering::Relaxed);
                            *thread_counters
                                .last_error
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
                            sleep_unless_stopped(Duration::from_secs(RETRY_SECONDS), &thread_stop);
                        }
                    }
                }
            })
            .map_err(|e| format!("could not start the click track thread: {e}"))?;
        println!(
            "click track playing: a thump every {} s at peak amplitude {} (shared mode, volume untouched)",
            config.period_s, config.amplitude
        );
        Ok(Self {
            config,
            stop,
            counters,
            handle: Some(handle),
        })
    }

    /// Seconds between clicks and the peak amplitude, for the pages.
    pub fn period_s(&self) -> f32 {
        self.config.period_s
    }

    pub fn amplitude(&self) -> f32 {
        self.config.amplitude
    }

    /// Stops playing and waits for the thread (it checks the flag every 100 ms).
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    pub fn report(&self) -> Value {
        json!({
            "period_s": self.config.period_s,
            "amplitude": self.config.amplitude,
            "starts": self.counters.starts.load(Ordering::Relaxed),
            "errors": self.counters.errors.load(Ordering::Relaxed),
            "last_error": self
                .counters
                .last_error
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        })
    }
}

impl Drop for ClickPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_levels_the_click_track_would_not_allow() {
        assert!(ClickPlayer::start(0.0).is_err());
        assert!(ClickPlayer::start(viz_capture::MAX_CLICK_AMPLITUDE + 0.01).is_err());
        assert!(ClickPlayer::start(f32::NAN).is_err());
    }
}
