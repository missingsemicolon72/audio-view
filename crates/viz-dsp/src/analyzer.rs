//! Streaming short-time Fourier transform (§6.1): mono samples in, one [`Analysis`] out per
//! hop. Every buffer is allocated in [`Analyzer::new`]; [`Analyzer::push`] never allocates.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use viz_features::{BAND_COUNT, BAND_EDGES_HZ, Onset, SPECTRUM_BINS};

use crate::agc::Agc;
use crate::config::{ConfigError, DspConfig};
use crate::level::{SILENCE_DBFS, normalize_db, to_dbfs};
use crate::onset::{OnsetOutput, Onsets};

/// Equivalent noise bandwidth of the Hann window, in bins. Summed bin power divided by it gives
/// a sine back its true amplitude, wherever the sine falls between bins.
const HANN_ENBW_BINS: f32 = 1.5;

/// One analysis frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Analysis {
    /// RMS of the samples in the window, linear full scale.
    pub rms: f32,
    /// Largest absolute sample in the window, linear full scale.
    pub peak: f32,
    /// RMS below [`DspConfig::silence_floor_dbfs`]; bands and spectrum are then all 0.
    pub silent: bool,
    /// Band levels as the amplitude of an equivalent sine, in dBFS.
    pub band_dbfs: [f32; BAND_COUNT],
    /// Band levels relative to each band's own long-term level (AGC, §6.2), 0 to 1: the usual
    /// level reads [`DspConfig::agc_reference_level`] (0.5), louder reads higher.
    pub bands: [f32; BAND_COUNT],
    /// The long-term level each band is judged against, in dBFS. Never below the noise floor.
    pub band_reference_dbfs: [f32; BAND_COUNT],
    /// Gain that would bring the whole signal's long-term level to
    /// [`DspConfig::agc_nominal_dbfs`], in dB. A debug readout; the signal is not changed.
    pub agc_gain_db: f32,
    /// Strength of the onset in each band on this frame, 0 to 1; 0 where there was none (§6.3).
    pub band_onset: [f32; BAND_COUNT],
    /// Kick, snare and hat events on this frame, and the strongest onset's strength. They are
    /// true for one analysis frame only; whoever thins the frames out must keep them.
    pub onset: Onset,
    /// Log-spaced bin levels mapped to 0 to 1 over the fixed display range, lowest frequency
    /// first.
    pub spectrum: [f32; SPECTRUM_BINS],
    /// Index of the newest sample in the window, counted from the first sample pushed.
    pub end_sample: u64,
}

impl Analysis {
    fn silence() -> Self {
        Self {
            rms: 0.0,
            peak: 0.0,
            silent: true,
            band_dbfs: [SILENCE_DBFS; BAND_COUNT],
            bands: [0.0; BAND_COUNT],
            band_reference_dbfs: [SILENCE_DBFS; BAND_COUNT],
            agc_gain_db: 0.0,
            band_onset: [0.0; BAND_COUNT],
            onset: Onset::default(),
            spectrum: [0.0; SPECTRUM_BINS],
            end_sample: 0,
        }
    }
}

/// Which FFT bins make up one band or spectrum bin.
#[derive(Debug, Clone, Copy, PartialEq)]
enum BinSpan {
    /// Bins `start..end` have their centre frequency inside the range.
    Bins { start: usize, end: usize },
    /// No bin centre lies inside the range. This happens at the low end of the log spectrum,
    /// where FFT bins are about 23 Hz apart. The magnitude is then interpolated linearly at
    /// the range's centre frequency, between bins `lower` and `lower + 1`. Taking the nearest
    /// bin instead gave several neighbouring spectrum bins the same value (flat steps in a bar
    /// visual) and misplaced low peaks.
    Between { lower: usize, fraction: f32 },
}

impl BinSpan {
    fn new(lo_hz: f32, hi_hz: f32, config: &DspConfig) -> Self {
        let hz_per_bin = config.sample_rate_hz / config.fft_size as f32;
        let last = config.fft_size / 2;
        let start = ((lo_hz / hz_per_bin).ceil() as usize).clamp(1, last);
        let end = ((hi_hz / hz_per_bin).ceil() as usize).clamp(1, last + 1);
        if end > start {
            return Self::Bins { start, end };
        }
        // Skip the DC bin, and keep `lower + 1` inside the spectrum.
        let position = ((lo_hz * hi_hz).sqrt() / hz_per_bin).clamp(1.0, (last - 1) as f32);
        let lower = position.floor() as usize;
        Self::Between {
            lower,
            fraction: position - lower as f32,
        }
    }

    /// Largest magnitude in the span (or the interpolated one).
    fn loudest(self, magnitude: &[f32]) -> f32 {
        match self {
            Self::Bins { start, end } => {
                magnitude[start..end].iter().fold(0.0f32, |a, &m| a.max(m))
            }
            Self::Between { lower, fraction } => {
                magnitude[lower] * (1.0 - fraction) + magnitude[lower + 1] * fraction
            }
        }
    }

    /// Amplitude of a sine carrying the span's energy: summed bin power over Hann's equivalent
    /// noise bandwidth, or the interpolated magnitude for a span between bins.
    fn amplitude(self, magnitude: &[f32]) -> f32 {
        match self {
            Self::Bins { start, end } => {
                let power: f32 = magnitude[start..end].iter().map(|m| m * m).sum();
                (power / HANN_ENBW_BINS).sqrt()
            }
            Self::Between { .. } => self.loudest(magnitude),
        }
    }
}

pub struct Analyzer {
    config: DspConfig,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// The last `fft_size` samples; `write_pos` is the oldest.
    history: Vec<f32>,
    write_pos: usize,
    filled: usize,
    since_frame: usize,
    total: u64,
    fft_in: Vec<f32>,
    fft_out: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// |X| scaled so that a full-scale sine centred on a bin reads 1.0.
    magnitude: Vec<f32>,
    magnitude_scale: f32,
    band_bins: [BinSpan; BAND_COUNT],
    spectrum_bins: [BinSpan; SPECTRUM_BINS],
    agc: Agc,
    onsets: Onsets,
    /// Log-compressed amplitude of each band in the previous frame (0 for silence), for the
    /// flux.
    previous_band_log: [f32; BAND_COUNT],
    /// There is a previous frame (or silence) to take the flux against.
    has_previous: bool,
    result: Analysis,
}

impl Analyzer {
    pub fn new(config: DspConfig) -> Result<Self, ConfigError> {
        config.validate()?;
        let n = config.fft_size;
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
        // Periodic Hann, the usual choice for overlapping analysis windows.
        let window: Vec<f32> = (0..n)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
            .collect();
        let window_sum: f32 = window.iter().sum();

        let band_bins =
            std::array::from_fn(|b| BinSpan::new(BAND_EDGES_HZ[b], BAND_EDGES_HZ[b + 1], &config));
        let ratio = config.spectrum_max_hz / config.spectrum_min_hz;
        let edge = |i: usize| config.spectrum_min_hz * ratio.powf(i as f32 / SPECTRUM_BINS as f32);
        let spectrum_bins = std::array::from_fn(|i| BinSpan::new(edge(i), edge(i + 1), &config));
        let frame_period_s = config.hop_size as f32 / config.sample_rate_hz;
        let agc = Agc::new(&config, frame_period_s);
        let onsets = Onsets::new(&config, frame_period_s);

        Ok(Self {
            fft_in: fft.make_input_vec(),
            fft_out: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            magnitude: vec![0.0; n / 2 + 1],
            magnitude_scale: 2.0 / window_sum,
            history: vec![0.0; n],
            write_pos: 0,
            filled: 0,
            since_frame: 0,
            total: 0,
            window,
            fft,
            band_bins,
            spectrum_bins,
            agc,
            onsets,
            previous_band_log: [0.0; BAND_COUNT],
            has_previous: false,
            result: Analysis::silence(),
            config,
        })
    }

    pub fn config(&self) -> &DspConfig {
        &self.config
    }

    /// Adds mono samples. `on_frame` runs once for every hop completed by them: the first frame
    /// comes when `fft_size` samples have arrived, then one every `hop_size` samples. How the
    /// input is split into calls does not change the output.
    pub fn push<F: FnMut(&Analysis)>(&mut self, samples: &[f32], mut on_frame: F) {
        let n = self.config.fft_size;
        for &sample in samples {
            self.history[self.write_pos] = sample;
            self.write_pos = (self.write_pos + 1) % n;
            self.total += 1;
            self.filled = (self.filled + 1).min(n);
            self.since_frame += 1;
            if self.filled == n && self.since_frame >= self.config.hop_size {
                self.since_frame = 0;
                self.analyze();
                on_frame(&self.result);
            }
        }
    }

    fn analyze(&mut self) {
        let n = self.config.fft_size;
        let mut sum_squares = 0.0f64;
        let mut peak = 0.0f32;
        for i in 0..n {
            let sample = self.history[(self.write_pos + i) % n];
            sum_squares += f64::from(sample) * f64::from(sample);
            peak = peak.max(sample.abs());
            self.fft_in[i] = sample * self.window[i];
        }
        let rms = (sum_squares / n as f64).sqrt() as f32;
        let end_sample = self.total - 1;
        let silent = to_dbfs(rms) < self.config.silence_floor_dbfs;
        // Only fails on wrong buffer lengths, which `new` rules out; treated as silence.
        let transformed = !silent
            && self
                .fft
                .process_with_scratch(&mut self.fft_in, &mut self.fft_out, &mut self.scratch)
                .is_ok();
        if !transformed {
            // Silence is not learned from: the long-term levels stay where they were. The
            // next sound is compared with silence, so a kick right after a pause still shows.
            let gate = self.agc.silent();
            let quiet = self.onsets.silent();
            if self.has_previous {
                self.previous_band_log = [0.0; BAND_COUNT];
            }
            self.result = Analysis {
                rms,
                peak,
                end_sample,
                bands: gate.bands,
                band_reference_dbfs: gate.band_reference_dbfs,
                agc_gain_db: gate.gain_db,
                band_onset: quiet.band_strength,
                onset: quiet.onset,
                ..Analysis::silence()
            };
            return;
        }

        for (m, x) in self.magnitude.iter_mut().zip(&self.fft_out) {
            *m = x.norm() * self.magnitude_scale;
        }
        let (floor, ceiling) = (
            self.config.display_floor_dbfs,
            self.config.display_ceiling_dbfs,
        );
        let mut band_dbfs = [SILENCE_DBFS; BAND_COUNT];
        let mut band_amplitude = [0.0; BAND_COUNT];
        for (b, span) in self.band_bins.iter().enumerate() {
            band_amplitude[b] = span.amplitude(&self.magnitude);
            band_dbfs[b] = to_dbfs(band_amplitude[b]);
        }
        let agc = self.agc.update(&band_dbfs, to_dbfs(rms));
        let change = self.band_change(&band_amplitude);
        // The very first frame has nothing to be compared with.
        let onsets = if self.has_previous {
            self.onsets.update(&change, &band_dbfs)
        } else {
            OnsetOutput::default()
        };
        self.has_previous = true;
        let mut spectrum = [0.0; SPECTRUM_BINS];
        for (s, span) in self.spectrum_bins.iter().enumerate() {
            spectrum[s] = normalize_db(to_dbfs(span.loudest(&self.magnitude)), floor, ceiling);
        }
        self.result = Analysis {
            rms,
            peak,
            silent: false,
            band_dbfs,
            bands: agc.bands,
            band_reference_dbfs: agc.band_reference_dbfs,
            agc_gain_db: agc.gain_db,
            band_onset: onsets.band_strength,
            onset: onsets.onset,
            spectrum,
            end_sample,
        };
    }

    /// Change of each band since the previous frame, in nepers of log-compressed amplitude
    /// (§6.3), positive for a rise. The onset detector uses the rises (half-wave rectified, so
    /// a note dying away is not an onset) and the size of the changes either way to set its
    /// threshold. The band's amplitude is the energy of all its bins, so a loud steady sound
    /// keeps the change small and weak noisy bins hardly move it; per-bin flux let those bins
    /// drown a kick in a dense bass mix (M2 task 2, `docs/tuning-log.md`). Records this
    /// frame's values for the next call.
    fn band_change(&mut self, amplitude: &[f32; BAND_COUNT]) -> [f32; BAND_COUNT] {
        let gamma = self.config.onset_log_gamma;
        let mut change = [0.0; BAND_COUNT];
        for (b, &a) in amplitude.iter().enumerate() {
            let log = (gamma * a).ln_1p();
            change[b] = log - self.previous_band_log[b];
            self.previous_band_log[b] = log;
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    /// About -40 dBFS: inside the default display range (-70 to -10 dBFS), so spectrum values
    /// do not clamp at 1 and a peak is unambiguous.
    const QUIET: f32 = 0.01;

    fn sine(frequency_hz: f32, amplitude: f32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| amplitude * (std::f32::consts::TAU * frequency_hz * i as f32 / SR).sin())
            .collect()
    }

    /// Deterministic white noise in [-amplitude, amplitude).
    fn noise(amplitude: f32, samples: usize) -> Vec<f32> {
        let mut state = 12_345u32;
        (0..samples)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                amplitude * ((state >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0)
            })
            .collect()
    }

    fn frames(samples: &[f32]) -> Vec<Analysis> {
        let mut analyzer = Analyzer::new(DspConfig::default()).unwrap();
        let mut out = Vec::new();
        analyzer.push(samples, |a| out.push(*a));
        out
    }

    fn last(samples: &[f32]) -> Analysis {
        *frames(samples).last().unwrap()
    }

    fn loudest_band(a: &Analysis) -> usize {
        (0..BAND_COUNT)
            .max_by(|&x, &y| a.band_dbfs[x].total_cmp(&a.band_dbfs[y]))
            .unwrap()
    }

    #[test]
    fn a_sine_lands_in_its_band_at_its_true_level() {
        // 440 Hz is in the low-mid band (150-500 Hz) and falls between FFT bins.
        let a = last(&sine(440.0, 0.5, 48_000));
        assert!(!a.silent);
        assert!((a.band_dbfs[2] - (-6.02)).abs() < 0.3, "{:?}", a.band_dbfs);
        for (b, db) in a.band_dbfs.iter().enumerate() {
            if b != 2 {
                assert!(*db < a.band_dbfs[2] - 25.0, "band {b} at {db} dBFS");
            }
        }
        assert!((a.rms - 0.5 / 2f32.sqrt()).abs() < 1e-3);
        assert!((a.peak - 0.5).abs() < 1e-3);
    }

    #[test]
    fn each_band_responds_to_a_tone_inside_it() {
        for (expected, hz) in [40.0, 100.0, 300.0, 1_000.0, 4_000.0, 10_000.0]
            .iter()
            .enumerate()
        {
            let a = last(&sine(*hz, 0.5, 48_000));
            assert_eq!(loudest_band(&a), expected, "{hz} Hz: {:?}", a.band_dbfs);
        }
    }

    #[test]
    fn the_spectrum_peak_sits_at_the_tone() {
        let config = DspConfig::default();
        let ratio = config.spectrum_max_hz / config.spectrum_min_hz;
        for hz in [60.0, 440.0, 2_500.0, 9_000.0] {
            let a = last(&sine(hz, QUIET, 48_000));
            let top = (0..SPECTRUM_BINS)
                .max_by(|&x, &y| a.spectrum[x].total_cmp(&a.spectrum[y]))
                .unwrap();
            let lo = config.spectrum_min_hz * ratio.powf(top as f32 / SPECTRUM_BINS as f32);
            let hi = config.spectrum_min_hz * ratio.powf((top + 1) as f32 / SPECTRUM_BINS as f32);
            // The peak can be one log bin off either side, or, at low frequencies, as far off as
            // one FFT bin (23.4 Hz at 2048 / 48 kHz): interpolating between two FFT bins
            // cannot peak between them, so the FFT's spacing limits how exactly the spectrum
            // can place a low tone.
            let width = hi / lo;
            let hz_per_bin = config.sample_rate_hz / config.fft_size as f32;
            let within_log_bin = hz >= lo / width && hz < hi * width;
            let within_fft_bin = hz >= lo - hz_per_bin && hz < hi + hz_per_bin;
            assert!(
                within_log_bin || within_fft_bin,
                "{hz} Hz peaked in bin {top} ({lo:.0}-{hi:.0} Hz)"
            );
        }
    }

    #[test]
    fn low_spectrum_bins_are_smooth_not_stepped() {
        // Below about 90 Hz the log bins are narrower than the FFT's 23 Hz spacing; each must
        // still get its own interpolated value rather than a copy of its neighbour's.
        let a = last(&sine(60.0, QUIET, 48_000));
        let config = DspConfig::default();
        let ratio = config.spectrum_max_hz / config.spectrum_min_hz;
        let low: Vec<f32> = (0..SPECTRUM_BINS)
            .filter(|&i| {
                config.spectrum_min_hz * ratio.powf((i + 1) as f32 / SPECTRUM_BINS as f32) < 90.0
            })
            .map(|i| a.spectrum[i])
            .collect();
        assert!(low.len() >= 8, "{} low bins", low.len());
        assert!(
            low.windows(2).all(|w| w[0] != w[1]),
            "repeated values: {low:?}"
        );
    }

    #[test]
    fn spectrum_levels_map_to_the_fixed_display_range() {
        let config = DspConfig::default();
        let peak = |a: &Analysis| a.spectrum.iter().fold(0.0f32, |m, &v| m.max(v));
        // A full-scale tone is above the ceiling, so its bin reads 1.
        assert_eq!(peak(&last(&sine(1_000.0, 1.0, 48_000))), 1.0);
        // A tone 30 dB below the ceiling reads halfway up the 60 dB range, give or take the
        // up to 1.4 dB a tone between two FFT bins loses.
        let amplitude = 10f32.powf((config.display_ceiling_dbfs - 30.0) / 20.0);
        let half = peak(&last(&sine(1_000.0, amplitude, 48_000)));
        assert!((half - 0.5).abs() < 0.04, "{half}");
    }

    /// Window length and hop of the default analysis: frame `k` covers samples
    /// `512 k .. 512 k + 2048`.
    const WINDOW: usize = 2048;
    const HOP: usize = 512;

    /// The first frame whose window starts at or after `sample`.
    fn first_frame_from(sample: usize) -> usize {
        sample.div_ceil(HOP)
    }

    /// The last frame whose window ends before `sample`.
    fn last_frame_before(sample: usize) -> usize {
        (sample - WINDOW) / HOP
    }

    /// A 60 Hz "kick" every half second, each decaying with a 60 ms time constant, over a steady
    /// 220 Hz bed a fifth of its peak, so the signal never drops below the noise gate and the
    /// loud and quiet versions can be compared. `amplitude` is the kick's peak.
    fn kicks_over_a_bed(amplitude: f32, seconds: usize) -> Vec<f32> {
        let rate = SR as usize;
        (0..seconds * rate)
            .map(|i| {
                let since_beat = (i % (rate / 2)) as f32 / SR;
                let envelope = (-since_beat / 0.06).exp();
                let kick = envelope * (std::f32::consts::TAU * 60.0 * i as f32 / SR).sin();
                let bed = 0.2 * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin();
                amplitude * (kick + bed)
            })
            .collect()
    }

    #[test]
    fn a_steady_tone_reads_as_typical_at_any_volume() {
        let config = DspConfig::default();
        // Loud (-6 dBFS) used to pin at 1; quiet (-46 dBFS) used to sit near the bottom.
        for amplitude in [0.5, 0.05, 0.005] {
            let a = last(&sine(1_000.0, amplitude, 15 * 48_000));
            assert!(
                (a.bands[3] - config.agc_reference_level).abs() < 0.02,
                "amplitude {amplitude} read {}",
                a.bands[3]
            );
        }
    }

    #[test]
    fn loud_and_quiet_versions_of_the_same_music_read_alike() {
        // 20 dB apart, both far above the noise floor and never gated.
        let loud = frames(&kicks_over_a_bed(0.5, 20));
        let quiet = frames(&kicks_over_a_bed(0.05, 20));
        assert_eq!(loud.len(), quiet.len());
        let end = last_frame_before(20 * SR as usize);
        let seconds = end - 3 * 93..=end;
        // Only bands whose long-term level sits well above the noise floor are compared. Below
        // the floor the AGC deliberately does not amplify, so a loud and a quiet version of a
        // band that is nearly empty read differently, by design.
        let floor = DspConfig::default().agc_min_reference_dbfs;
        let mut worst = 0.0f32;
        let mut compared = 0;
        for b in 0..BAND_COUNT {
            if quiet[end].band_reference_dbfs[b] < floor + 10.0 {
                continue;
            }
            compared += 1;
            for (l, q) in loud[seconds.clone()].iter().zip(&quiet[seconds.clone()]) {
                worst = worst.max((l.bands[b] - q.bands[b]).abs());
            }
        }
        assert!(
            compared >= 3,
            "only {compared} bands were well above the floor"
        );
        assert!(worst < 0.02, "bands differ by {worst}");
        // And the kicks still stand out: the bass bands swing, they are not flattened.
        let swing = |b: usize| {
            let values: Vec<f32> = loud[seconds.clone()].iter().map(|a| a.bands[b]).collect();
            values.iter().fold(0.0f32, |m, &v| m.max(v))
                - values.iter().fold(1.0f32, |m, &v| m.min(v))
        };
        let bass_swing = swing(0).max(swing(1));
        assert!(
            bass_swing > 0.3,
            "kicks only swing the bass by {bass_swing}"
        );
    }

    #[test]
    fn a_drop_reads_bigger_than_the_build_up_before_it() {
        // 20 s at -34 dBFS, then 12 dB louder.
        let (build_end, drop_end) = (20 * SR as usize, 23 * SR as usize);
        let mut signal = sine(1_000.0, 0.02, build_end);
        signal.extend(sine(1_000.0, 0.08, drop_end - build_end));
        let out = frames(&signal);
        let build = out[last_frame_before(build_end)].bands[3];
        let first_second = out[first_frame_from(build_end + SR as usize)].bands[3];
        let third_second = out[last_frame_before(drop_end)].bands[3];
        assert!((build - 0.5).abs() < 0.02, "build reads {build}");
        assert!(
            first_second > build + 0.25,
            "drop reads {first_second} against {build}"
        );
        assert!(
            third_second < first_second,
            "the AGC adapts: {third_second} after {first_second}"
        );
        assert!(
            third_second > build,
            "but slowly: still above the build after 3 s"
        );
    }

    #[test]
    fn a_quiet_part_reads_quiet_and_only_slowly_comes_back_up() {
        // 30 s loud, then 60 s that is 12 dB quieter.
        let (loud_end, total) = (30 * SR as usize, 90 * SR as usize);
        let mut signal = sine(1_000.0, 0.2, loud_end);
        signal.extend(sine(1_000.0, 0.05, total - loud_end));
        let out = frames(&signal);
        let two_seconds_in = out[first_frame_from(loud_end + 2 * SR as usize)].bands[3];
        let end = out[last_frame_before(total)].bands[3];
        assert!(
            two_seconds_in < 0.1,
            "2 s into the quiet part it reads {two_seconds_in}"
        );
        assert!(end > two_seconds_in + 0.2, "it recovers: {end} after 60 s");
        assert!(
            end < 0.5,
            "but has not got all the way back after 60 s: {end}"
        );
    }

    #[test]
    fn silence_is_not_learned_from_and_stays_silent() {
        let (music_end, silence_end) = (15 * SR as usize, 25 * SR as usize);
        let mut signal = sine(1_000.0, 0.1, music_end);
        signal.extend(vec![0.0; silence_end - music_end]);
        signal.extend(sine(1_000.0, 0.1, 2 * SR as usize));
        let out = frames(&signal);
        let reference = out[last_frame_before(music_end)].band_reference_dbfs[3];
        // Frames whose windows lie wholly in the silence.
        let during = &out[first_frame_from(music_end)..=last_frame_before(silence_end)];
        assert!(
            during
                .iter()
                .all(|a| a.silent && a.bands == [0.0; BAND_COUNT])
        );
        // The long-term level did not drift while nothing played (the 0.05 dB allows for the
        // few frames before the window was fully silent)...
        assert!(
            during
                .iter()
                .all(|a| (a.band_reference_dbfs[3] - reference).abs() < 0.05)
        );
        let first = during.first().unwrap().band_reference_dbfs[3];
        assert!(during.iter().all(|a| a.band_reference_dbfs[3] == first));
        // ...so the music that comes back reads as typical at once.
        let resumed = out.last().unwrap().bands[3];
        assert!((resumed - 0.5).abs() < 0.03, "resumed at {resumed}");
        assert!(out.iter().all(|a| a.bands.iter().all(|b| b.is_finite())));
    }

    #[test]
    fn noise_below_the_floor_is_not_amplified() {
        // A loud tone keeps the whole signal above the gate; a 100 Hz tone at -75 dBFS is
        // 15 dB under the -60 dBFS floor and must not be brought up to "typical".
        let loud = sine(1_000.0, 0.1, 20 * 48_000);
        let weak = sine(100.0, 10f32.powf(-75.0 / 20.0), 20 * 48_000);
        let mixed: Vec<f32> = loud.iter().zip(&weak).map(|(a, b)| a + b).collect();
        let a = last(&mixed);
        assert!(!a.silent);
        assert!(
            (a.bands[3] - 0.5).abs() < 0.02,
            "loud band reads {}",
            a.bands[3]
        );
        assert_eq!(a.bands[1], 0.0, "the weak bass band reads {}", a.bands[1]);
        assert_eq!(
            a.band_reference_dbfs[1],
            DspConfig::default().agc_min_reference_dbfs
        );
    }

    #[test]
    fn the_gain_readout_brings_the_long_term_level_to_nominal() {
        let config = DspConfig::default();
        // Amplitude 0.1 has an RMS of -23.0 dBFS.
        let a = last(&sine(1_000.0, 0.1, 15 * 48_000));
        let rms_dbfs = 20.0 * a.rms.log10();
        assert!(
            (a.agc_gain_db - (config.agc_nominal_dbfs - rms_dbfs)).abs() < 0.3,
            "gain {} for {rms_dbfs} dBFS",
            a.agc_gain_db
        );
    }

    #[test]
    fn silence_and_quiet_noise_stay_silent() {
        let a = last(&vec![0.0; 48_000]);
        assert!(a.silent);
        assert_eq!(a.bands, [0.0; BAND_COUNT]);
        assert_eq!(a.spectrum, [0.0; SPECTRUM_BINS]);

        // Uniform noise of amplitude A has RMS A / sqrt(3): this is about -70 dBFS.
        let quiet = last(&noise(0.000_55, 48_000));
        assert!(quiet.silent, "rms {}", quiet.rms);
        assert_eq!(quiet.bands, [0.0; BAND_COUNT]);

        let loud = last(&noise(0.5, 48_000));
        assert!(!loud.silent);
        assert!(loud.bands.iter().all(|&b| b > 0.0));
    }

    #[test]
    fn emits_one_frame_per_hop_after_the_first_window() {
        let out = frames(&vec![0.0; 48_000]);
        // (48000 - 2048) / 512 + 1 = 90.75, so 90 frames.
        assert_eq!(out.len(), 90);
        assert_eq!(out[0].end_sample, 2_047);
        assert_eq!(out[1].end_sample, 2_047 + 512);
        assert_eq!(out[89].end_sample, 2_047 + 89 * 512);
        assert!(frames(&vec![0.0; 2_047]).is_empty());
    }

    #[test]
    fn output_does_not_depend_on_how_input_is_split() {
        let signal = noise(0.3, 30_000);
        let whole = frames(&signal);
        let mut analyzer = Analyzer::new(DspConfig::default()).unwrap();
        let mut pieces = Vec::new();
        let mut rest: &[f32] = &signal;
        for size in [1, 7, 333, 512, 4_000].iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (chunk, tail) = rest.split_at((*size).min(rest.len()));
            analyzer.push(chunk, |a| pieces.push(*a));
            rest = tail;
        }
        assert_eq!(whole, pieces);
    }

    #[test]
    fn is_deterministic() {
        let signal = noise(0.3, 20_000);
        assert_eq!(frames(&signal), frames(&signal));
    }
}
