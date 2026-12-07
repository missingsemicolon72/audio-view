//! Calibration click track (M1): a low "thump" with a short tick on top, once per period, for
//! lining the picture up with the sound by ear and eye (the visual-delay slider, CLAUDE.md §4.4).
//! Music is a poor reference for that: in a dense mix the glow is flat and nothing stands out.
//! A clean thump from silence is not.
//!
//! [`ClickTrack`] makes the samples (pure and deterministic, so tests can run them through the
//! analyzer without playing anything). [`play_click_track`] plays them on the default output
//! device in shared mode. It never changes volume, mute or the device choice (G3), and the level
//! is capped at [`MAX_AMPLITUDE`]. The sound is audible: announce before running it.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};

use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

use crate::{BYTES_PER_SAMPLE, CHANNELS, CaptureError, SAMPLE_RATE_HZ};

/// Largest allowed peak amplitude, linear (about -14 dBFS).
pub const MAX_AMPLITUDE: f32 = 0.2;
/// Longest wait for the device to ask for more audio before the stop flag is checked, ms.
const EVENT_TIMEOUT_MS: u32 = 100;
/// The thump ends with a linear fade over this long, so it never stops with a click, seconds.
const FADE_OUT_S: f32 = 0.01;

/// Shape and level of the click track. Units are in the field names.
#[derive(Debug, Clone, PartialEq)]
pub struct ClickConfig {
    /// Time between clicks, seconds.
    pub period_s: f32,
    /// Silence before the first click, seconds, so the first one starts from nothing.
    pub lead_in_s: f32,
    /// Pitch of the thump at its start and after it has settled, Hz. It glides down, like a
    /// kick drum.
    pub thump_start_hz: f32,
    pub thump_end_hz: f32,
    /// Time constant of the glide from start to end pitch, seconds.
    pub thump_glide_s: f32,
    /// Time constant of the thump's fade, seconds.
    pub thump_decay_s: f32,
    /// Length of the thump before it is cut, seconds.
    pub thump_length_s: f32,
    /// Pitch and length of the tick at the very start, Hz and seconds: a sharp onset to judge
    /// timing by. It has no bass, so the bass glow ignores it.
    pub tick_hz: f32,
    pub tick_length_s: f32,
    /// Level of the tick relative to the thump, 0 to 1.
    pub tick_gain: f32,
    /// Peak amplitude of the whole click, linear, 0 to [`MAX_AMPLITUDE`].
    pub amplitude: f32,
}

impl Default for ClickConfig {
    fn default() -> Self {
        Self {
            period_s: 1.0,
            lead_in_s: 2.0,
            thump_start_hz: 150.0,
            thump_end_hz: 55.0,
            thump_glide_s: 0.02,
            thump_decay_s: 0.05,
            thump_length_s: 0.3,
            tick_hz: 2_000.0,
            tick_length_s: 0.004,
            tick_gain: 0.5,
            // About -22 dBFS: clearly quieter than music at the same volume setting.
            amplitude: 0.08,
        }
    }
}

impl ClickConfig {
    /// Checks every field; the message names the one that is wrong.
    pub fn validate(&self) -> Result<(), &'static str> {
        let nyquist = SAMPLE_RATE_HZ as f32 / 2.0;
        let positive = |x: f32| x.is_finite() && x > 0.0;
        if !positive(self.period_s) || !positive(self.thump_length_s) {
            return Err("period_s and thump_length_s must be positive");
        }
        if self.thump_length_s + 0.05 > self.period_s {
            return Err("period_s must leave at least 50 ms of silence after the thump");
        }
        if !self.lead_in_s.is_finite() || self.lead_in_s < 0.0 {
            return Err("lead_in_s must be zero or more");
        }
        let in_band = |hz: f32| hz.is_finite() && hz >= 20.0 && hz < nyquist;
        if !in_band(self.thump_start_hz) || !in_band(self.thump_end_hz) || !in_band(self.tick_hz) {
            return Err("pitches must be between 20 Hz and the Nyquist frequency");
        }
        if !positive(self.thump_glide_s) || !positive(self.thump_decay_s) {
            return Err("thump_glide_s and thump_decay_s must be positive");
        }
        if !positive(self.tick_length_s) || !(0.0..=1.0).contains(&self.tick_gain) {
            return Err("tick_length_s must be positive and tick_gain between 0 and 1");
        }
        if !(self.amplitude > 0.0 && self.amplitude <= MAX_AMPLITUDE) {
            return Err("amplitude must be above 0 and at most MAX_AMPLITUDE");
        }
        Ok(())
    }
}

/// The samples of the click track, one mono sample at a time, forever.
pub struct ClickTrack {
    lead_in: usize,
    cycle: Vec<f32>,
    position: usize,
}

impl ClickTrack {
    pub fn new(config: &ClickConfig, sample_rate_hz: u32) -> Result<Self, &'static str> {
        config.validate()?;
        let rate = sample_rate_hz as f32;
        let frames = |seconds: f32| (seconds * rate).round() as usize;
        let mut cycle = vec![0.0f32; frames(config.period_s)];

        // The thump: a sine whose pitch glides down, fading out exponentially.
        let thump_frames = frames(config.thump_length_s).min(cycle.len());
        let fade_frames = frames(FADE_OUT_S).max(1);
        let mut phase = 0.0f32;
        for (i, sample) in cycle.iter_mut().take(thump_frames).enumerate() {
            let t = i as f32 / rate;
            let hz = config.thump_end_hz
                + (config.thump_start_hz - config.thump_end_hz) * (-t / config.thump_glide_s).exp();
            phase = (phase + TAU * hz / rate) % TAU;
            let fade_out = ((thump_frames - i) as f32 / fade_frames as f32).min(1.0);
            *sample = (-t / config.thump_decay_s).exp() * fade_out * phase.sin();
        }

        // The tick: a short Hann-windowed sine on top, for a sharp start.
        let tick_frames = frames(config.tick_length_s).clamp(2, cycle.len());
        for (i, sample) in cycle.iter_mut().take(tick_frames).enumerate() {
            let window = 0.5 * (1.0 - (TAU * i as f32 / (tick_frames - 1) as f32).cos());
            *sample += config.tick_gain * window * (TAU * config.tick_hz * i as f32 / rate).sin();
        }

        // Scale so the loudest sample is exactly `amplitude`.
        let peak = cycle.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        if peak > 0.0 {
            let scale = config.amplitude / peak;
            cycle.iter_mut().for_each(|s| *s *= scale);
        }
        Ok(Self {
            lead_in: frames(config.lead_in_s),
            cycle,
            position: 0,
        })
    }

    /// Writes the next `out.len()` mono samples.
    pub fn fill(&mut self, out: &mut [f32]) {
        for sample in out {
            *sample = if self.lead_in > 0 {
                self.lead_in -= 1;
                0.0
            } else {
                let value = self.cycle[self.position];
                self.position = (self.position + 1) % self.cycle.len();
                value
            };
        }
    }
}

/// Plays the click track on the default output device until `stop` is set. Shared mode only.
/// Returns an error if the device cannot be opened or disappears; the caller decides whether
/// to try again (for example after a default-device change).
pub fn play_click_track(config: &ClickConfig, stop: &AtomicBool) -> Result<(), CaptureError> {
    let mut track = ClickTrack::new(config, SAMPLE_RATE_HZ).map_err(CaptureError::ClickConfig)?;
    let com = wasapi::initialize_mta();
    if com.is_err() {
        return Err(CaptureError::Com(com.0));
    }
    let device = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
    let mut client = device.get_iaudioclient()?;
    let (default_period, _) = client.get_device_period()?;
    let format = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        SAMPLE_RATE_HZ as usize,
        CHANNELS,
        None,
    );
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: default_period,
    };
    client.initialize_client(&format, Direction::Render, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let render = client.get_audiorenderclient()?;
    let buffer_frames = client.get_buffer_size()? as usize;
    let mut mono = vec![0.0f32; buffer_frames];
    let mut bytes = vec![0u8; buffer_frames * CHANNELS * BYTES_PER_SAMPLE];

    client.start_stream()?;
    while !stop.load(Ordering::Relaxed) {
        match event.wait_for_event(EVENT_TIMEOUT_MS) {
            Ok(()) => {}
            Err(WasapiError::EventTimeout) => continue,
            Err(error) => return Err(error.into()),
        }
        let space = (client.get_available_space_in_frames()? as usize).min(buffer_frames);
        if space == 0 {
            continue;
        }
        track.fill(&mut mono[..space]);
        let (samples, _) =
            bytes[..space * CHANNELS * BYTES_PER_SAMPLE].as_chunks_mut::<BYTES_PER_SAMPLE>();
        let (frames, _) = samples.as_chunks_mut::<CHANNELS>();
        for (frame, value) in frames.iter_mut().zip(&mono[..space]) {
            for channel in frame {
                *channel = value.to_le_bytes();
            }
        }
        render.write_to_device(&bytes[..space * CHANNELS * BYTES_PER_SAMPLE], None)?;
    }
    client.stop_stream()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use viz_dsp::{Analyzer, DspConfig};

    fn render(config: &ClickConfig, seconds: f32) -> Vec<f32> {
        let mut track = ClickTrack::new(config, SAMPLE_RATE_HZ).unwrap();
        let mut out = vec![0.0; (seconds * SAMPLE_RATE_HZ as f32) as usize];
        track.fill(&mut out);
        out
    }

    #[test]
    fn rejects_bad_settings() {
        let bad = |change: fn(&mut ClickConfig)| {
            let mut c = ClickConfig::default();
            change(&mut c);
            c.validate().is_err()
        };
        assert!(ClickConfig::default().validate().is_ok());
        assert!(bad(|c| c.amplitude = 0.0));
        assert!(bad(|c| c.amplitude = MAX_AMPLITUDE + 0.01));
        assert!(bad(|c| c.period_s = 0.3));
        assert!(bad(|c| c.thump_end_hz = 5.0));
        assert!(bad(|c| c.tick_hz = 30_000.0));
        assert!(bad(|c| c.tick_gain = 1.5));
        assert!(bad(|c| c.lead_in_s = -1.0));
        assert!(bad(|c| c.thump_decay_s = f32::NAN));
    }

    #[test]
    fn starts_with_silence_then_repeats_exactly_every_period() {
        let config = ClickConfig::default();
        let rate = SAMPLE_RATE_HZ as usize;
        let out = render(&config, 5.0);
        let lead = 2 * rate;
        assert!(
            out[..lead].iter().all(|&s| s == 0.0),
            "lead-in must be silent"
        );
        assert!(
            out[lead..lead + 200].iter().any(|&s| s != 0.0),
            "first click starts at once"
        );
        // Click n starts n periods after the lead-in, sample for sample.
        assert_eq!(out[lead..lead + rate], out[lead + rate..lead + 2 * rate]);
        // Between clicks (after the thump has been cut) there is silence.
        assert!(out[lead + rate / 2..lead + rate].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn the_loudest_sample_is_the_configured_amplitude_and_never_clips() {
        for amplitude in [0.01, 0.08, MAX_AMPLITUDE] {
            let config = ClickConfig {
                amplitude,
                ..ClickConfig::default()
            };
            let peak = render(&config, 4.0)
                .iter()
                .fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(
                (peak - amplitude).abs() < 1e-6,
                "peak {peak} for {amplitude}"
            );
        }
    }

    #[test]
    fn is_deterministic() {
        let config = ClickConfig::default();
        assert_eq!(render(&config, 3.0), render(&config, 3.0));
    }

    #[test]
    fn fill_gives_the_same_samples_in_any_chunking() {
        let config = ClickConfig::default();
        let whole = render(&config, 3.0);
        let mut track = ClickTrack::new(&config, SAMPLE_RATE_HZ).unwrap();
        let mut pieced = Vec::new();
        for size in [1usize, 479, 480, 1000, 96_000].iter().cycle().take(40) {
            let mut chunk = vec![0.0; *size];
            track.fill(&mut chunk);
            pieced.extend(chunk);
        }
        let n = pieced.len().min(whole.len());
        assert_eq!(pieced[..n], whole[..n]);
    }

    /// What the analysis sees: the thump must reach the bass bands the glow listens to, strongly
    /// enough to light it, and the silence between clicks must stay below the noise gate.
    #[test]
    fn the_analysis_sees_a_clear_bass_thump_and_clean_silence() {
        let config = ClickConfig::default();
        let mut analyzer = Analyzer::new(DspConfig::default()).unwrap();
        let samples = render(&config, 5.0);
        let rate = SAMPLE_RATE_HZ as u64;
        let first_click = 2 * rate;
        let mut loudest_bass = 0.0f32;
        let mut loudest_treble = 0.0f32;
        let mut quiet_silent = true;
        analyzer.push(&samples, |a| {
            let into_click = a.end_sample.saturating_sub(first_click);
            // Frames ending within the first 150 ms of a click, then 600 ms to 900 ms after it.
            if a.end_sample >= first_click && (into_click % rate) < rate * 3 / 20 {
                loudest_bass = loudest_bass.max(a.bands[0].max(a.bands[1]));
                loudest_treble = loudest_treble.max(a.bands[5]);
            }
            if a.end_sample >= first_click && (into_click % rate) > rate * 6 / 10 {
                quiet_silent &= a.silent;
            }
            if a.end_sample < first_click {
                quiet_silent &= a.silent;
            }
        });
        // The bass glow maps 0.15 to 0.75 onto 0 to 1; a click must reach well into it.
        assert!(loudest_bass > 0.55, "bass band only reached {loudest_bass}");
        assert!(
            loudest_treble < 0.3,
            "the tick should not dominate the treble: {loudest_treble}"
        );
        assert!(quiet_silent, "silence between clicks must read as silent");
    }
}
