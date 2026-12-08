//! Onset detection against synthetic ground truth (CLAUDE.md §6.3, §11.1): drum patterns with
//! known hit times, run through the real analyzer. A hit counts as found if the matching kind
//! of event arrives within 64 ms after it (and not more than 11 ms before, for the window's
//! sake), and the same event must not fire twice for one hit.

use viz_dsp::synth::{self, add_at};
use viz_dsp::{Analyzer, DspConfig};

const SR: f32 = 48_000.0;
/// 120 BPM: a beat every half second.
const BEAT: usize = 24_000;
const EIGHTH: usize = BEAT / 2;
const SECONDS: usize = 12;
/// Events in the first seconds are ignored while the detector learns what is normal.
const WARM_UP: usize = 2 * SR as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Kick,
    Snare,
    Hat,
}

#[derive(Debug, Clone, Copy)]
struct Event {
    /// Index of the newest sample of the frame.
    at: i64,
    kick: bool,
    snare: bool,
    hat: bool,
}

impl Event {
    fn is(&self, kind: Kind) -> bool {
        match kind {
            Kind::Kick => self.kick,
            Kind::Snare => self.snare,
            Kind::Hat => self.hat,
        }
    }
}

fn detect_with(signal: &[f32], config: DspConfig) -> Vec<Event> {
    let mut analyzer = Analyzer::new(config).unwrap();
    let mut events = Vec::new();
    analyzer.push(signal, |a| {
        if a.onset.kick || a.onset.snare || a.onset.hat {
            events.push(Event {
                at: a.end_sample as i64,
                kick: a.onset.kick,
                snare: a.onset.snare,
                hat: a.onset.hat,
            });
        }
    });
    events
}

fn detect(signal: &[f32]) -> Vec<Event> {
    detect_with(signal, DspConfig::default())
}

/// Whether an event at `at` belongs to a hit at `hit`.
fn belongs(at: i64, hit: usize) -> bool {
    let after = at - hit as i64;
    (-512..3_072).contains(&after)
}

#[derive(Debug)]
struct Score {
    /// Hits after the warm-up.
    hits: usize,
    found: usize,
    /// Hits that got more than one event.
    doubled: usize,
    /// Events of this kind that belong to no hit of this kind.
    stray: usize,
    /// The slowest event after its hit, in ms.
    slowest_ms: f32,
}

/// How well events of `kind` match the hits of `kind` in `truth`.
fn score(truth: &[(usize, Kind)], events: &[Event], kind: Kind) -> Score {
    let hits: Vec<usize> = truth.iter().filter(|t| t.1 == kind).map(|t| t.0).collect();
    let counted: Vec<usize> = hits.iter().copied().filter(|&h| h >= WARM_UP).collect();
    let mut found = 0;
    let mut doubled = 0;
    let mut slowest_ms = 0.0f32;
    for &hit in &counted {
        let mine: Vec<&Event> = events
            .iter()
            .filter(|e| e.is(kind) && belongs(e.at, hit))
            .collect();
        if let Some(first) = mine.first() {
            found += 1;
            slowest_ms = slowest_ms.max((first.at - hit as i64) as f32 / SR * 1000.0);
        }
        doubled += usize::from(mine.len() > 1);
    }
    let stray = events
        .iter()
        .filter(|e| e.is(kind) && e.at >= WARM_UP as i64)
        .filter(|e| !hits.iter().any(|&h| belongs(e.at, h)))
        .count();
    Score {
        hits: counted.len(),
        found,
        doubled,
        stray,
        slowest_ms,
    }
}

fn recall(s: &Score) -> f32 {
    s.found as f32 / s.hits.max(1) as f32
}

/// `count` copies of `hit`, `every` samples apart, as (signal, truth).
fn pattern(
    hit: &dyn Fn(usize) -> Vec<f32>,
    every: usize,
    kind: Kind,
) -> (Vec<f32>, Vec<(usize, Kind)>) {
    let mut signal = vec![0.0; SECONDS * SR as usize];
    let mut truth = Vec::new();
    for i in 0..signal.len() / every {
        add_at(&mut signal, &hit(i), i * every);
        truth.push((i * every, kind));
    }
    (signal, truth)
}

fn kicks() -> (Vec<f32>, Vec<(usize, Kind)>) {
    let kick = synth::kick(SR, 0.5);
    pattern(&|_| kick.clone(), BEAT, Kind::Kick)
}

fn snares() -> (Vec<f32>, Vec<(usize, Kind)>) {
    pattern(&|i| synth::snare(SR, 0.4, i as u32 + 1), BEAT, Kind::Snare)
}

fn hats() -> (Vec<f32>, Vec<(usize, Kind)>) {
    pattern(&|i| synth::hat(SR, 0.2, i as u32 + 1), EIGHTH, Kind::Hat)
}

/// Kick on beats 1 and 3, snare on 2 and 4, a hat on every eighth.
fn full_beat() -> (Vec<f32>, Vec<(usize, Kind)>) {
    let kick = synth::kick(SR, 0.5);
    let mut signal = vec![0.0; SECONDS * SR as usize];
    let mut truth = Vec::new();
    for i in 0..signal.len() / EIGHTH {
        let at = i * EIGHTH;
        add_at(&mut signal, &synth::hat(SR, 0.15, 100 + i as u32), at);
        truth.push((at, Kind::Hat));
        match i % 8 {
            0 | 4 => {
                add_at(&mut signal, &kick, at);
                truth.push((at, Kind::Kick));
            }
            2 | 6 => {
                add_at(&mut signal, &synth::snare(SR, 0.4, 200 + i as u32), at);
                truth.push((at, Kind::Snare));
            }
            _ => {}
        }
    }
    (signal, truth)
}

/// A steady bass note with its harmonics and a noise bed, under a kick on every beat. The bed
/// is as loud as the kick (0.5 against 0.5 peak), so only the rise stands out.
fn dense_bass() -> (Vec<f32>, Vec<(usize, Kind)>) {
    let n = SECONDS * SR as usize;
    let mut signal = synth::sine(55.0, 0.3, SR, n);
    for (multiple, amplitude) in [(2.0, 0.2), (3.0, 0.12), (4.0, 0.08)] {
        add_at(
            &mut signal,
            &synth::sine(55.0 * multiple, amplitude, SR, n),
            0,
        );
    }
    add_at(&mut signal, &synth::white_noise(5, 0.03, n), 0);
    let kick = synth::kick(SR, 0.5);
    let mut truth = Vec::new();
    for i in 0..n / BEAT {
        add_at(&mut signal, &kick, i * BEAT);
        truth.push((i * BEAT, Kind::Kick));
    }
    (signal, truth)
}

#[test]
fn kicks_are_found_on_time_once_and_not_mistaken_for_other_drums() {
    let (signal, truth) = kicks();
    let events = detect(&signal);
    let k = score(&truth, &events, Kind::Kick);
    eprintln!("kicks alone: {k:?}");
    assert_eq!(k.found, k.hits, "{k:?}");
    assert_eq!((k.doubled, k.stray), (0, 0), "{k:?}");
    assert!(k.slowest_ms < 30.0, "latency {} ms", k.slowest_ms);
    assert!(
        events.iter().all(|e| !e.snare && !e.hat),
        "a kick is only a kick"
    );
}

#[test]
fn snares_are_found_once_and_not_mistaken_for_kicks() {
    let (signal, truth) = snares();
    let events = detect(&signal);
    let s = score(&truth, &events, Kind::Snare);
    eprintln!("snares alone: {s:?}");
    assert_eq!(s.found, s.hits, "{s:?}");
    assert_eq!(s.doubled, 0, "{s:?}");
    assert!(s.slowest_ms < 30.0, "latency {} ms", s.slowest_ms);
    assert!(events.iter().all(|e| !e.kick), "a snare is not a kick");
}

#[test]
fn hats_are_found_and_not_mistaken_for_snares() {
    let (signal, truth) = hats();
    let events = detect(&signal);
    let h = score(&truth, &events, Kind::Hat);
    eprintln!("hats alone: {h:?}");
    assert!(recall(&h) >= 0.85, "{h:?}");
    assert_eq!((h.doubled, h.stray), (0, 0), "{h:?}");
    assert!(events.iter().all(|e| !e.kick), "a hat is not a kick");
    let snare_flags = events
        .iter()
        .filter(|e| e.snare && e.at >= WARM_UP as i64)
        .count();
    assert!(snare_flags <= 2, "{snare_flags} hats were called snares");
}

#[test]
fn a_full_beat_gets_every_drum_in_the_right_place() {
    let (signal, truth) = full_beat();
    let events = detect(&signal);
    let k = score(&truth, &events, Kind::Kick);
    let s = score(&truth, &events, Kind::Snare);
    eprintln!("full beat: kick {k:?} / snare {s:?}");
    assert_eq!(k.found, k.hits, "{k:?}");
    assert_eq!((k.doubled, k.stray), (0, 0), "{k:?}");
    assert!(recall(&s) >= 0.9, "{s:?}");
    // The downbeat has a hat on top of the kick: that must not look like a snare.
    assert_eq!((s.doubled, s.stray), (0, 0), "{s:?}");
    // A hat that falls on a snare is reported as the snare (a snare has treble too), so only
    // the other hats are counted.
    let free_hats: Vec<(usize, Kind)> = truth
        .iter()
        .copied()
        .filter(|&(at, kind)| {
            kind != Kind::Hat || !truth.iter().any(|&(o, k)| k == Kind::Snare && o == at)
        })
        .collect();
    let h = score(&free_hats, &events, Kind::Hat);
    eprintln!("full beat: hat (not under a snare) {h:?}");
    assert!(recall(&h) >= 0.9, "{h:?}");
    assert_eq!((h.doubled, h.stray), (0, 0), "{h:?}");
}

#[test]
fn a_kick_in_a_dense_bass_mix_is_found() {
    // The owner's finding (M1 listening checkpoint): with the bass always loud, the kicks must
    // still stand out.
    let (signal, truth) = dense_bass();
    let events = detect(&signal);
    let k = score(&truth, &events, Kind::Kick);
    eprintln!("dense bass mix: {k:?}");
    assert!(recall(&k) >= 0.9, "{k:?}");
    assert!(
        k.doubled * 5 <= k.hits,
        "too many kicks reported twice: {k:?}"
    );
    assert!(k.stray * 2 <= k.hits, "too many strays: {k:?}");
    assert!(events.iter().all(|e| !e.snare), "no snares in a bass mix");
}

#[test]
fn silence_and_steady_sounds_have_no_onsets() {
    let n = SECONDS * SR as usize;
    let mut chord = synth::sine(220.0, 0.2, SR, n);
    add_at(&mut chord, &synth::sine(277.0, 0.2, SR, n), 0);
    add_at(&mut chord, &synth::sine(330.0, 0.2, SR, n), 0);
    let mut low_passed = synth::white_noise(4, 0.6, n);
    let mut y = 0.0f32;
    for x in &mut low_passed {
        y += 0.1 * (*x - y);
        *x = y * 2.5;
    }
    let steady: [(&str, Vec<f32>); 5] = [
        ("silence", vec![0.0; n]),
        ("white noise", synth::white_noise(9, 0.3, n)),
        ("low-passed noise", low_passed),
        ("chord", chord),
        ("bass note", synth::sine(55.0, 0.4, SR, n)),
    ];
    for (name, signal) in steady {
        let events = detect(&signal);
        let after_warm_up = events.iter().filter(|e| e.at >= WARM_UP as i64).count();
        assert_eq!(
            after_warm_up, 0,
            "{name}: {after_warm_up} onsets in a steady sound"
        );
    }
}

#[test]
fn detection_does_not_depend_on_how_loud_the_music_is() {
    let kick_at = |amplitude: f32| {
        let kick = synth::kick(SR, amplitude);
        let (signal, truth) = pattern(&|_| kick.clone(), BEAT, Kind::Kick);
        score(&truth, &detect(&signal), Kind::Kick)
    };
    for amplitude in [0.5, 0.05, 0.01] {
        let k = kick_at(amplitude);
        assert_eq!(k.found, k.hits, "amplitude {amplitude}: {k:?}");
        assert_eq!((k.doubled, k.stray), (0, 0), "amplitude {amplitude}: {k:?}");
    }
}

#[test]
fn a_kick_right_after_a_pause_is_found() {
    // 3 s of silence, then kicks: the first kick must not be swallowed by the detector's
    // memory of silence.
    let kick = synth::kick(SR, 0.5);
    let mut signal = vec![0.0; 9 * SR as usize];
    let mut truth = Vec::new();
    for i in 0..6 {
        let at = 3 * SR as usize + i * BEAT;
        add_at(&mut signal, &kick, at);
        truth.push((at, Kind::Kick));
    }
    let events = detect_with(&signal, DspConfig::default());
    let first = truth[0].0;
    assert!(
        events.iter().any(|e| e.kick && belongs(e.at, first)),
        "the first kick after the pause was not found: {events:?}"
    );
}

#[test]
fn detection_is_deterministic() {
    let (signal, _) = full_beat();
    let a: Vec<i64> = detect(&signal).iter().map(|e| e.at).collect();
    let b: Vec<i64> = detect(&signal).iter().map(|e| e.at).collect();
    assert_eq!(a, b);
    assert!(!a.is_empty());
}
