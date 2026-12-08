//! Onset detection (CLAUDE.md §6.3): finds the moments where something in a band gets
//! suddenly louder (a kick, a snare, a hat), and sorts them into `kick`, `snare` and `hat`.
//!
//! The onset detection function of a band is its half-wave rectified, log-compressed flux: how
//! much the log of the band's amplitude rose since the previous frame (spectral flux, Dixon,
//! "Onset detection revisited", DAFx 2006; Bello et al., "A tutorial on onset detection in
//! music signals", IEEE Trans. Speech and Audio Processing 2005). It is taken on the energy of
//! the whole band, as in Klapuri's multi-band method ("Sound onset detection by applying
//! psychoacoustic knowledge", ICASSP 1999), not bin by bin: summed over bins, a loud steady
//! sound keeps the function small, and the many weak noisy bins that a per-bin flux counts
//! equally no longer drown a kick in a dense bass mix. The log compression follows Böck,
//! Krebs and Schedl, "Evaluating the online capabilities of onset detection methods", ISMIR
//! 2012. An onset is a rise of that function above an adaptive threshold: the median plus k
//! times the median absolute deviation (Bello et al.) of the size of the band's recent
//! changes, with a refractory period after each onset.
//!
//! Clean-room, from the papers (G7). Real time and causal: a frame is judged on its own and
//! the past, never the future, and nothing allocates after [`Onsets::new`].

use viz_features::BAND_COUNT;

use crate::config::DspConfig;

/// Sub and bass: a kick drum lives here (§6.3).
const KICK_BANDS: [usize; 2] = [0, 1];
/// The mid band: a snare's onset shows up here, a kick's attack only splashes into it.
const SNARE_BODY_BAND: usize = 3;
/// The bands (low-mid, mid, high-mid) over which a snare is flat.
const SNARE_FLAT_BANDS: [usize; 3] = [2, 3, 4];
/// Bands that make a mid-band onset "broadband" (high-mid and treble), so a snare and not a
/// lone mid note.
const SNARE_BROADBAND_BANDS: [usize; 2] = [4, 5];
/// The treble band: a hat (§6.3).
const HAT_BAND: usize = 5;

/// What happened in one frame, as seen by the visuals (§4.3 `onset`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Onset {
    /// Strength of the strongest onset in any band this frame, 0 to 1; 0 when there was none.
    pub strength: f32,
    pub kick: bool,
    pub snare: bool,
    pub hat: bool,
}

/// Result of [`Onsets::update`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OnsetOutput {
    /// Strength of the onset in each band this frame, 0 to 1; 0 where there was none.
    pub band_strength: [f32; BAND_COUNT],
    pub onset: Onset,
}

/// Settings of every detector, derived from [`DspConfig`].
#[derive(Debug, Clone, Copy)]
struct Params {
    k: f32,
    min_flux: f32,
    refractory_frames: u32,
    min_history_frames: usize,
    full_strength_ratio: f32,
    class_ratio: f32,
    kick_min_tilt_db: f32,
    snare_flatness_db: f32,
    kick_refractory_frames: u32,
}

/// The detector of one band.
struct BandDetector {
    /// The size of the last `history.len()` changes, as a ring.
    history: Vec<f32>,
    next: usize,
    count: usize,
    scratch: Vec<f32>,
    previous: f32,
    cooldown: u32,
    /// Ready for the next onset: the flux has been below the threshold since the last one. A
    /// hit whose flux stays high for a while is one onset, not one every refractory period.
    armed: bool,
}

/// What a detector says about one frame.
#[derive(Debug, Clone, Copy, Default)]
struct Verdict {
    /// 0 when there was no onset.
    strength: f32,
    /// The flux relative to the threshold (0 during warm-up). 1 or more means "at or over".
    ratio: f32,
}

impl BandDetector {
    fn new(history_frames: usize) -> Self {
        Self {
            history: vec![0.0; history_frames],
            next: 0,
            count: 0,
            scratch: vec![0.0; history_frames],
            previous: 0.0,
            cooldown: 0,
            armed: true,
        }
    }

    /// Median and median absolute deviation of the history. Uses the scratch buffer, so it
    /// allocates nothing.
    fn median_and_mad(&mut self) -> (f32, f32) {
        let n = self.count.min(self.history.len());
        self.scratch[..n].copy_from_slice(&self.history[..n]);
        let middle = n / 2;
        let median = *self.scratch[..n]
            .select_nth_unstable_by(middle, f32::total_cmp)
            .1;
        for x in &mut self.scratch[..n] {
            *x = (*x - median).abs();
        }
        let mad = *self.scratch[..n]
            .select_nth_unstable_by(middle, f32::total_cmp)
            .1;
        (median, mad)
    }

    /// `change` is the band's change since the last frame, in nepers, positive for a rise. Only
    /// a rise can be an onset (the flux); the size of the change in either direction is what
    /// the threshold is built from. (The rectified flux alone is zero about half the time, so
    /// its median and MAD sit at 0 and the threshold would collapse to the floor.)
    fn update(&mut self, change: f32, p: &Params) -> Verdict {
        let flux = change.max(0.0);
        self.cooldown = self.cooldown.saturating_sub(1);
        let mut verdict = Verdict::default();
        // Until enough changes have been seen to say what is normal, only the floor applies.
        // That is safe, because a rise from silence is far above it, and it means a track
        // that opens with a kick does not lose its first beat.
        let threshold = if self.count >= p.min_history_frames {
            let (median, mad) = self.median_and_mad();
            (median + p.k * mad).max(p.min_flux)
        } else {
            p.min_flux
        };
        verdict.ratio = flux / threshold;
        if flux < threshold {
            self.armed = true;
        }
        // Only a rising flux starts an onset; one that stays high after it does not.
        if flux >= threshold && flux > self.previous && self.cooldown == 0 && self.armed {
            verdict.strength = (flux / (p.full_strength_ratio * threshold)).clamp(0.0, 1.0);
            self.cooldown = p.refractory_frames;
            self.armed = false;
        }
        self.history[self.next] = change.abs();
        self.next = (self.next + 1) % self.history.len();
        self.count += 1;
        self.previous = flux;
        verdict
    }

    /// A silent frame: the history is kept (it is not learned from), the rest starts afresh.
    fn silence(&mut self) {
        self.previous = 0.0;
        self.cooldown = 0;
        self.armed = true;
    }
}

/// The onset detectors of all bands, and the sorting into kick, snare and hat.
pub struct Onsets {
    bands: [BandDetector; BAND_COUNT],
    params: Params,
    /// Frames left before another kick event may be reported.
    kick_cooldown: u32,
}

impl Onsets {
    /// `frame_period_s` is the time between analysis frames (hop over sample rate).
    pub fn new(config: &DspConfig, frame_period_s: f32) -> Self {
        let frames = |seconds: f32| (seconds / frame_period_s).round().max(1.0) as usize;
        let history_frames = frames(config.onset_history_s);
        Self {
            bands: std::array::from_fn(|_| BandDetector::new(history_frames)),
            params: Params {
                k: config.onset_threshold_k,
                min_flux: config.onset_min_flux,
                refractory_frames: (config.onset_refractory_s / frame_period_s).ceil() as u32,
                min_history_frames: frames(config.onset_min_history_s).min(history_frames),
                full_strength_ratio: config.onset_full_strength_ratio,
                class_ratio: config.onset_class_ratio,
                kick_min_tilt_db: config.onset_kick_min_tilt_db,
                snare_flatness_db: config.onset_snare_flatness_db,
                kick_refractory_frames: (config.onset_kick_refractory_s / frame_period_s).ceil()
                    as u32,
            },
            kick_cooldown: 0,
        }
    }

    /// Judges one frame from the change (nepers, positive for a rise) and the level (dBFS) of
    /// each band.
    pub fn update(
        &mut self,
        change: &[f32; BAND_COUNT],
        band_dbfs: &[f32; BAND_COUNT],
    ) -> OnsetOutput {
        let p = self.params;
        let verdicts: [Verdict; BAND_COUNT] =
            std::array::from_fn(|b| self.bands[b].update(change[b], &p));
        let fired = |b: usize| verdicts[b].strength > 0.0;
        // "Active" is looser than "fired": it lets bands whose flux rose on the same frame
        // count together even if one of them stayed a hair under its own threshold.
        let active = |b: usize| verdicts[b].ratio >= p.class_ratio;

        // The spectral tilt, bass level minus high-mid and treble level, says whether a bass
        // onset is a kick: a kick is bass-heavy (30 to 55 dB of tilt on a synthetic kick), the
        // little bass in a snare's noise is not. Onsets alone cannot say: a snare's noise has
        // a little bass, and a kick's attack splashes into the mid band.
        let bass_level = KICK_BANDS
            .iter()
            .fold(f32::NEG_INFINITY, |m, &b| m.max(band_dbfs[b]));
        let high_level = SNARE_BROADBAND_BANDS
            .iter()
            .fold(f32::NEG_INFINITY, |m, &b| m.max(band_dbfs[b]));
        let tilt_db = bass_level - high_level;
        // A kick's pitch falls from the bass band into the sub band, so its energy shows up as
        // two band onsets some 55 ms apart. One drum hit is one kick event.
        self.kick_cooldown = self.kick_cooldown.saturating_sub(1);
        let kick_candidate = tilt_db >= p.kick_min_tilt_db && KICK_BANDS.iter().any(|&b| fired(b));
        let kick = kick_candidate && self.kick_cooldown == 0;
        if kick {
            self.kick_cooldown = p.kick_refractory_frames;
        }
        // A snare is flat from its shell (150 Hz and up) to its wires (a few kHz): the low-mid,
        // mid and high-mid levels lie close together (5 dB on a synthetic snare). A kick falls
        // steeply across that range and a hat rises steeply (25 to 30 dB), so a kick with a hat
        // on top, the downbeat of most music, is not taken for a snare.
        let (lowest, highest) = SNARE_FLAT_BANDS
            .iter()
            .map(|&b| band_dbfs[b])
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| {
                (lo.min(d), hi.max(d))
            });
        let flat = highest - lowest <= p.snare_flatness_db;
        let snare =
            flat && fired(SNARE_BODY_BAND) && SNARE_BROADBAND_BANDS.iter().any(|&b| active(b));
        // A snare has treble in it too; any other treble onset is a hat.
        let hat = fired(HAT_BAND) && !snare;

        let band_strength = std::array::from_fn(|b| verdicts[b].strength);
        OnsetOutput {
            band_strength,
            onset: Onset {
                strength: band_strength.iter().fold(0.0f32, |m, &s| m.max(s)),
                kick,
                snare,
                hat,
            },
        }
    }

    /// A silent frame: nothing is detected and nothing is learned.
    pub fn silent(&mut self) -> OnsetOutput {
        self.bands.iter_mut().for_each(BandDetector::silence);
        self.kick_cooldown = 0;
        OnsetOutput::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD_S: f32 = 512.0 / 48_000.0;

    fn onsets() -> Onsets {
        Onsets::new(&DspConfig::default(), PERIOD_S)
    }

    /// Band levels (dBFS) with a spectral tilt of 20 dB, which lets both a kick and a snare
    /// through (kick at least +6 dB, snare at most +25 dB).
    const NEUTRAL: [f32; BAND_COUNT] = [-20.0, -20.0, -25.0, -30.0, -40.0, -40.0];

    fn step(onsets: &mut Onsets, change: [f32; BAND_COUNT]) -> OnsetOutput {
        onsets.update(&change, &NEUTRAL)
    }

    /// Band levels with the given tilt: bass minus high-mid and treble.
    fn levels_with_tilt(tilt_db: f32) -> [f32; BAND_COUNT] {
        let (bass, high) = (-30.0, -30.0 - tilt_db);
        [bass, bass, -35.0, -35.0, high, high]
    }

    /// Flux that is the same in every band, so each detector sees the same series.
    fn all(value: f32) -> [f32; BAND_COUNT] {
        [value; BAND_COUNT]
    }

    /// Steady background flux with small deterministic wobble.
    fn background(i: usize) -> f32 {
        0.1 + 0.02 * ((i * 7919) % 13) as f32 / 13.0
    }

    fn warm_up(onsets: &mut Onsets, frames: usize) {
        for i in 0..frames {
            assert_eq!(step(onsets, all(background(i))).onset, Onset::default());
        }
    }

    #[test]
    fn during_warm_up_only_the_fixed_floor_applies() {
        let mut onsets = onsets();
        // Wobble under the floor is ignored, but a big spike in the first frames is a real
        // onset: a track may open with a kick.
        for i in 0..10 {
            let flux = if i == 3 { 5.0 } else { background(i) };
            let onset = step(&mut onsets, all(flux)).onset;
            assert_eq!(onset.kick, i == 3, "frame {i}: {onset:?}");
        }
    }

    #[test]
    fn a_spike_over_a_steady_background_fires_once_with_a_strength() {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        let spike = step(&mut onsets, all(2.0));
        assert!(spike.onset.kick, "a spike in the bass bands is a kick");
        assert!(spike.onset.strength > 0.9, "{}", spike.onset.strength);
        assert!(spike.band_strength.iter().all(|&s| s > 0.0));
        // The flux stays high for a few frames: still one onset, not a burst of them.
        for _ in 0..3 {
            assert_eq!(step(&mut onsets, all(2.0)).onset.strength, 0.0);
        }
    }

    #[test]
    fn the_refractory_period_is_at_least_50_ms() {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        let mut fired_at = Vec::new();
        // A flux that is high on every other frame re-arms the detector each time, so only
        // the refractory period holds it back from firing every other frame.
        for i in 0..40 {
            let flux = if i % 2 == 0 { 1.5 } else { 0.1 };
            if step(&mut onsets, all(flux)).onset.strength > 0.0 {
                fired_at.push(i);
            }
        }
        assert!(fired_at.len() >= 2, "{fired_at:?}");
        for pair in fired_at.windows(2) {
            let gap_s = (pair[1] - pair[0]) as f32 * PERIOD_S;
            assert!(gap_s >= 0.05, "{gap_s} s between onsets");
        }
    }

    #[test]
    fn a_flux_that_stays_high_is_the_new_normal() {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        let mut count = 0;
        // 3 s of steady, much higher flux: at most the first jump fires.
        for _ in 0..280 {
            if step(&mut onsets, all(1.0)).onset.strength > 0.0 {
                count += 1;
            }
        }
        assert!(count <= 1, "{count} onsets from a steady flux");
    }

    #[test]
    fn a_hit_that_stays_loud_for_a_while_fires_once() {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        let mut count = 0;
        // Flux that stays far above the threshold for 20 frames and wobbles upward now and
        // then, like a long drum hit, outlasts the refractory period but must not refire.
        for i in 0..20 {
            let flux = 1.5 + 0.1 * (i % 3) as f32;
            count += usize::from(step(&mut onsets, all(flux)).onset.strength > 0.0);
        }
        assert_eq!(count, 1);
        // Once the flux has fallen back, the next hit is found.
        for _ in 0..10 {
            step(&mut onsets, all(0.1));
        }
        assert!(step(&mut onsets, all(1.5)).onset.kick);
    }

    /// What every band's onset says when all of them rise at once, for the given levels.
    fn all_rise(levels: &[f32; BAND_COUNT]) -> Onset {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        onsets.update(&all(2.0), levels).onset
    }

    #[test]
    fn the_spectral_tilt_decides_whether_a_bass_onset_is_a_kick() {
        let c = DspConfig::default();
        // Bass-heavy: a kick.
        assert!(all_rise(&levels_with_tilt(c.onset_kick_min_tilt_db + 1.0)).kick);
        // About flat or treble-heavy: the little bass in a snare's noise, not a kick.
        let flat = all_rise(&levels_with_tilt(c.onset_kick_min_tilt_db - 1.0));
        assert!(!flat.kick && flat.snare, "{flat:?}");
    }

    #[test]
    fn a_snare_is_flat_across_the_mids_a_kick_falls_and_a_hat_rises() {
        let c = DspConfig::default();
        let spread = c.onset_snare_flatness_db;
        // Bass, bass, low-mid, mid, high-mid, treble.
        let shape = |low_mid: f32, mid: f32, high_mid: f32| {
            all_rise(&[-30.0, -30.0, low_mid, mid, high_mid, -40.0])
        };
        let snare = shape(-40.0, -42.0, -41.0);
        assert!(snare.snare && !snare.hat, "flat: {snare:?}");
        let edge = shape(-40.0, -40.0 - spread + 1.0, -40.0);
        assert!(edge.snare, "just inside the limit: {edge:?}");
        // A kick with a hat on top: the mids fall steeply, the hat's treble is up.
        let kick_and_hat = shape(-40.0, -56.0, -65.0);
        assert!(kick_and_hat.kick && !kick_and_hat.snare, "{kick_and_hat:?}");
        assert!(kick_and_hat.hat, "the hat on top is still a hat");
        // A hat alone: the mids rise steeply.
        let hat = shape(-72.0, -56.0, -42.0);
        assert!(hat.hat && !hat.snare, "{hat:?}");
    }

    #[test]
    fn one_kick_is_one_event_even_when_two_bands_fire_apart() {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        let c = DspConfig::default();
        let frames_per_kick_refractory = (c.onset_kick_refractory_s / PERIOD_S).ceil() as usize;
        let mut kicks = Vec::new();
        // Bass fires, then the sub band fires 5 frames (53 ms) later, as a falling kick does.
        for i in 0..frames_per_kick_refractory + 4 {
            let mut change = all(background(i));
            if i == 0 {
                change[1] = 2.0;
            }
            if i == 5 {
                change[0] = 2.0;
            }
            if step(&mut onsets, change).onset.kick {
                kicks.push(i);
            }
        }
        assert_eq!(
            kicks,
            vec![0],
            "the sub band's second onset must not count again"
        );
    }

    #[test]
    fn the_threshold_never_drops_below_the_flux_floor() {
        let mut onsets = onsets();
        // Perfectly steady flux has no spread, so the threshold would sit at the median: tiny
        // wobbles must not count.
        for _ in 0..200 {
            step(&mut onsets, all(0.02));
        }
        let floor = DspConfig::default().onset_min_flux;
        assert_eq!(step(&mut onsets, all(floor * 0.9)).onset, Onset::default());
        assert!(step(&mut onsets, all(floor * 3.0)).onset.kick);
    }

    #[test]
    fn bands_are_sorted_into_kick_snare_and_hat() {
        let cold = |bands: &[usize]| {
            let mut onsets = onsets();
            warm_up(&mut onsets, 100);
            let mut flux = all(background(100));
            for &b in bands {
                flux[b] = 2.0;
            }
            step(&mut onsets, flux).onset
        };
        let kick = cold(&[0, 1]);
        assert!(kick.kick && !kick.snare && !kick.hat);
        let snare = cold(&[2, 3, 4, 5]);
        assert!(
            snare.snare && !snare.kick && !snare.hat,
            "a snare is not also a hat"
        );
        let hat = cold(&[5]);
        assert!(hat.hat && !hat.snare && !hat.kick);
        let hat_with_high_mid = cold(&[4, 5]);
        assert!(hat_with_high_mid.hat && !hat_with_high_mid.snare);
        let lone_mid = cold(&[3]);
        assert!(
            !lone_mid.snare,
            "a mid onset with nothing above it is not a snare"
        );
        assert!(!cold(&[2]).snare && !cold(&[2]).kick && !cold(&[2]).hat);
    }

    #[test]
    fn silence_is_not_learned_from_and_clears_the_state() {
        let mut onsets = onsets();
        warm_up(&mut onsets, 100);
        for _ in 0..500 {
            assert_eq!(onsets.silent(), OnsetOutput::default());
        }
        // The background is remembered, so a spike straight after the pause still fires.
        assert!(step(&mut onsets, all(2.0)).onset.kick);
    }
}
