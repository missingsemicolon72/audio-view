//! WASAPI loopback capture: the system mix and, later, one chosen app (CLAUDE.md §5).
//! This is the only crate where `unsafe` is allowed (G9), and every block needs a
//! `// SAFETY:` comment. The capture callback must never allocate, lock, log or block (§8.2).
//!
//! - [`run_capture`] opens a shared-mode, event-driven loopback stream for
//!   [`Source::SystemMix`] or [`Source::Application`] and hands interleaved `f32` packets to a
//!   sink on the capture thread, until told to stop or restart through [`CaptureControl`].
//! - [`DefaultDeviceWatcher`] reports when Windows changes the default output device, so a
//!   system-mix capture can reopen on the new one (§5).
//! - [`packet_ring`] carries mono packets and their arrival times from the capture thread to
//!   the analysis thread, lock-free.
//! - [`LevelMeter`] turns packets into RMS and peak levels.
//! - [`play_click_track`] plays the (audible) calibration click track for lining up the visual
//!   delay by ear.

mod click;
mod ring;

use std::sync::atomic::{AtomicBool, Ordering};

pub use click::{ClickConfig, ClickTrack, MAX_AMPLITUDE as MAX_CLICK_AMPLITUDE, play_click_track};
pub use ring::{PacketReader, PacketWriter, packet_ring};
use wasapi::{
    AudioCaptureClient, AudioClient, DeviceEnumerator, DeviceEventCallbacks,
    DeviceEventRegistration, Direction, Handle, Role, SampleType, StreamMode, WasapiError,
    WaveFormat,
};

/// Oldest Windows build with process loopback (`AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` in
/// Microsoft's documentation; CLAUDE.md §3).
pub const PROCESS_LOOPBACK_MIN_BUILD: u32 = 20_348;

/// Sample rate requested from WASAPI, in Hz. Shared mode converts the device mix to it.
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// Channels requested from WASAPI. Analysis downmixes to mono later (§5).
pub const CHANNELS: usize = 2;

/// Level reported for digital silence, in dBFS.
pub const SILENCE_DBFS: f32 = -120.0;

/// Bytes in one `f32` sample.
const BYTES_PER_SAMPLE: usize = 4;

/// How long the capture thread waits for WASAPI before checking the stop flag, in milliseconds.
const EVENT_TIMEOUT_MS: u32 = 100;

/// Smallest read buffer, in frames (one second). Packets are far smaller; this only guards
/// against a stream that reports a tiny or no buffer size.
const MIN_BUFFER_FRAMES: usize = SAMPLE_RATE_HZ as usize;

/// The build number of the running Windows, read with `RtlGetVersion` (not affected by
/// compatibility shims the way `GetVersionEx` is).
pub fn windows_build() -> u32 {
    windows_version::OsVersion::current().build
}

/// Whether per-app (process loopback) capture is available on this Windows build.
pub fn supports_process_loopback(build: u32) -> bool {
    build >= PROCESS_LOOPBACK_MIN_BUILD
}

/// What to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Everything played on the default output device.
    SystemMix,
    /// What one process plays. With `include_tree`, its child processes too: browsers and
    /// Electron apps play audio from a child process, so target the root and include the tree
    /// (§5).
    Application { pid: u32, include_tree: bool },
}

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error(
        "per-app capture needs Windows build {PROCESS_LOOPBACK_MIN_BUILD} or later; this is build {0}"
    )]
    ProcessLoopbackUnsupported(u32),
    #[error("could not initialise COM on the capture thread (HRESULT {0:#010x})")]
    Com(i32),
    #[error("click track: {0}")]
    ClickConfig(&'static str),
    #[error(transparent)]
    Wasapi(#[from] WasapiError),
}

/// One packet from WASAPI. Borrowed from the capture thread's buffer for the duration of the
/// sink call only.
#[derive(Debug)]
pub struct Packet<'a> {
    /// Interleaved samples, `CHANNELS` per frame, nominally -1 to 1.
    pub samples: &'a [f32],
    /// WASAPI flagged the packet as silent; `samples` are zeros then.
    pub silent: bool,
    /// WASAPI reported a gap in the stream before this packet.
    pub discontinuity: bool,
}

/// Flags another thread sets to end a running [`run_capture`].
#[derive(Debug, Default)]
pub struct CaptureControl {
    /// End the capture for good.
    pub stop: AtomicBool,
    /// End this stream so the caller can reopen it, for example on a new default device.
    /// Cleared when `run_capture` opens a stream, since that stream already uses the device
    /// that is current then.
    pub restart: AtomicBool,
}

/// Why [`run_capture`] returned without an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureEnd {
    Stopped,
    RestartRequested,
}

/// Captures `source` on the calling thread until `control` asks it to stop or restart.
///
/// `sink` runs on this thread for every packet and must not allocate, lock, log or block
/// (G9). All buffers are allocated once, before the stream starts. When nothing is playing,
/// system-mix loopback delivers no packets; that is reported as no sink calls, not as an
/// error. A device that disappears mid-stream ends the capture with an error; the caller
/// decides whether to reopen.
pub fn run_capture<F>(
    source: Source,
    control: &CaptureControl,
    mut sink: F,
) -> Result<CaptureEnd, CaptureError>
where
    F: FnMut(Packet<'_>),
{
    if matches!(source, Source::Application { .. }) {
        let build = windows_build();
        if !supports_process_loopback(build) {
            return Err(CaptureError::ProcessLoopbackUnsupported(build));
        }
    }
    let com = wasapi::initialize_mta();
    if com.is_err() {
        return Err(CaptureError::Com(com.0));
    }
    control.restart.store(false, Ordering::Relaxed);

    let format = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        SAMPLE_RATE_HZ as usize,
        CHANNELS,
        None,
    );
    let mut client = match source {
        Source::SystemMix => DeviceEnumerator::new()?
            .get_default_device(Direction::Render)?
            .get_iaudioclient()?,
        Source::Application { pid, include_tree } => {
            AudioClient::new_application_loopback_client(pid, include_tree)?
        }
    };
    // Capturing from a render device is loopback. Shared mode only (G3); auto-convert makes
    // WASAPI deliver our format whatever the device mix format is.
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    let frames = client
        .get_buffer_size()
        .map(|f| f as usize)
        .unwrap_or(0)
        .max(MIN_BUFFER_FRAMES);
    let mut bytes = vec![0u8; frames * CHANNELS * BYTES_PER_SAMPLE];
    let mut samples = vec![0f32; frames * CHANNELS];

    client.start_stream()?;
    let pumped = pump(
        &capture,
        &event,
        control,
        &mut bytes,
        &mut samples,
        &mut sink,
    );
    let stopped = client.stop_stream();
    let end = pumped?;
    stopped?;
    Ok(end)
}

/// The capture loop proper: no allocation, no locks, no logging (G9).
fn pump<F>(
    capture: &AudioCaptureClient,
    event: &Handle,
    control: &CaptureControl,
    bytes: &mut [u8],
    samples: &mut [f32],
    sink: &mut F,
) -> Result<CaptureEnd, CaptureError>
where
    F: FnMut(Packet<'_>),
{
    loop {
        if control.stop.load(Ordering::Relaxed) {
            return Ok(CaptureEnd::Stopped);
        }
        if control.restart.swap(false, Ordering::Relaxed) {
            return Ok(CaptureEnd::RestartRequested);
        }
        match event.wait_for_event(EVENT_TIMEOUT_MS) {
            // A timeout only means nothing is playing right now.
            Ok(()) | Err(WasapiError::EventTimeout) => {}
            Err(error) => return Err(error.into()),
        }
        while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            let (frames, info) = capture.read_from_device(bytes)?;
            let count = frames as usize * CHANNELS;
            let (chunks, _) = bytes[..count * BYTES_PER_SAMPLE].as_chunks::<BYTES_PER_SAMPLE>();
            for (sample, chunk) in samples.iter_mut().zip(chunks) {
                *sample = f32::from_le_bytes(*chunk);
            }
            sink(Packet {
                samples: &samples[..count],
                silent: info.flags.silent,
                discontinuity: info.flags.data_discontinuity,
            });
        }
    }
}

/// Calls `on_change` whenever Windows changes the default output device, so a system-mix
/// capture can reopen on the new one (§5: headphones plugged in, Bluetooth connected).
/// Notifications stop when the watcher is dropped. `on_change` runs on a Windows notification
/// thread and must return quickly; setting [`CaptureControl::restart`] is the intended use.
pub struct DefaultDeviceWatcher {
    _registration: DeviceEventRegistration,
}

impl DefaultDeviceWatcher {
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Result<Self, CaptureError> {
        let com = wasapi::initialize_mta();
        if com.is_err() {
            return Err(CaptureError::Com(com.0));
        }
        let enumerator = DeviceEnumerator::new()?;
        let mut callbacks = DeviceEventCallbacks::new();
        callbacks.set_default_device_callback(move |direction, role, _id| {
            // System-mix capture opens the default render device; Windows reports one change
            // per role, and either of these means the device we would open has changed.
            if direction == Direction::Render && matches!(role, Role::Console | Role::Multimedia) {
                on_change();
            }
        });
        Ok(Self {
            _registration: enumerator.register_notification_callback(callbacks)?,
        })
    }
}

/// Accumulates RMS and peak over interleaved samples. No allocation; safe to use in a sink.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct LevelMeter {
    sum_squares: f64,
    peak: f32,
    count: u64,
}

impl LevelMeter {
    pub fn push(&mut self, samples: &[f32]) {
        for &sample in samples {
            self.sum_squares += f64::from(sample) * f64::from(sample);
            self.peak = self.peak.max(sample.abs());
        }
        self.count += samples.len() as u64;
    }

    /// Root mean square of everything pushed since the last reset, linear (0 to 1 for
    /// full-scale signals). 0 when nothing was pushed.
    pub fn rms(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        (self.sum_squares / self.count as f64).sqrt() as f32
    }

    /// Largest absolute sample since the last reset, linear.
    pub fn peak(&self) -> f32 {
        self.peak
    }

    /// Number of samples (not frames) pushed since the last reset.
    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Converts a linear amplitude (1.0 = full scale) to dBFS, never below [`SILENCE_DBFS`].
pub fn to_dbfs(amplitude: f32) -> f32 {
    if amplitude <= 0.0 {
        return SILENCE_DBFS;
    }
    (20.0 * amplitude.log10()).max(SILENCE_DBFS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: f32 = 1e-3;

    fn sine(amplitude: f32, frequency_hz: f32, seconds: f32) -> Vec<f32> {
        let frames = (SAMPLE_RATE_HZ as f32 * seconds) as usize;
        (0..frames)
            .flat_map(|i| {
                let t = i as f32 / SAMPLE_RATE_HZ as f32;
                let v = amplitude * (std::f32::consts::TAU * frequency_hz * t).sin();
                [v; CHANNELS]
            })
            .collect()
    }

    #[test]
    fn process_loopback_needs_build_20348() {
        assert!(!supports_process_loopback(19_045)); // Windows 10 22H2
        assert!(!supports_process_loopback(20_347));
        assert!(supports_process_loopback(20_348));
        assert!(supports_process_loopback(26_300));
    }

    #[test]
    fn reads_a_plausible_windows_build() {
        // Windows 10 RTM was build 10240; anything lower means the call failed.
        assert!(windows_build() >= 10_240, "build {}", windows_build());
    }

    #[test]
    fn sine_rms_is_amplitude_over_root_two() {
        let mut meter = LevelMeter::default();
        meter.push(&sine(0.5, 440.0, 1.0));
        assert!(
            (meter.rms() - 0.5 / 2f32.sqrt()).abs() < TOLERANCE,
            "rms {}",
            meter.rms()
        );
        assert!(meter.peak() <= 0.5 + TOLERANCE && meter.peak() > 0.5 - TOLERANCE);
        assert_eq!(meter.count(), SAMPLE_RATE_HZ as u64 * CHANNELS as u64);
    }

    #[test]
    fn counts_negative_peaks_and_accumulates_across_pushes() {
        let mut meter = LevelMeter::default();
        meter.push(&[0.1, -0.8]);
        meter.push(&[0.2]);
        assert_eq!(meter.peak(), 0.8);
        assert_eq!(meter.count(), 3);
        let expected = ((0.01f64 + 0.64 + 0.04) / 3.0).sqrt() as f32;
        assert!((meter.rms() - expected).abs() < 1e-6);
    }

    #[test]
    fn empty_and_reset_meters_read_zero() {
        let mut meter = LevelMeter::default();
        assert_eq!(meter.rms(), 0.0);
        meter.push(&[0.9; 8]);
        meter.reset();
        assert_eq!(meter, LevelMeter::default());
    }

    #[test]
    fn converts_to_dbfs() {
        assert!(to_dbfs(1.0).abs() < TOLERANCE);
        assert!((to_dbfs(0.5) + 6.0206).abs() < TOLERANCE);
        assert!((to_dbfs(0.05) + 26.0206).abs() < TOLERANCE);
        assert_eq!(to_dbfs(0.0), SILENCE_DBFS);
        assert_eq!(to_dbfs(-0.5), SILENCE_DBFS);
        assert_eq!(to_dbfs(1e-12), SILENCE_DBFS);
    }
}
