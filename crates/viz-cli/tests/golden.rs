//! Golden feature summaries (CLAUDE.md §11.2): every preset, analysed through the engine
//! pipeline, must still come out as recorded in `tests/golden/<preset>.json`, within the
//! tolerances of `golden::Tolerance`.
//!
//! After a deliberate change to the analysis, regenerate the files and look at the diff:
//!
//!   UPDATE_GOLDEN=1 cargo test -p viz-cli --test golden
//!
//! and log the change in `docs/tuning-log.md` (G10).

use std::path::PathBuf;

use viz_cli::analyze::analyze;
use viz_cli::golden::{self, Golden, Tolerance};
use viz_cli::presets::{self, Options, Preset};
use viz_dsp::scenes::HitKind;

fn path_of(preset: Preset) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(format!("{}.json", preset.name()))
}

/// The golden summaries are made with the default settings of `synth`.
fn analysed(preset: Preset) -> (Golden, usize) {
    let options = Options::default();
    let scene = preset.build(&options);
    let frames = analyze(&scene.signal, 48_000).unwrap();
    let golden = golden::summarize(&preset.name(), options.seconds, options.bpm, &frames);
    (golden, scene.hits.len())
}

fn load(preset: Preset) -> Result<Golden, String> {
    let path = path_of(preset);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        format!(
            "no golden file {}; create it with UPDATE_GOLDEN=1 cargo test -p viz-cli --test golden",
            path.display()
        )
    })?;
    serde_json::from_str(&text)
        .map_err(|e| format!("{} is not a golden summary: {e}", path.display()))
}

#[test]
fn every_preset_matches_its_golden_summary() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let mut failures = Vec::new();
    for preset in presets::ALL {
        let (actual, _) = analysed(preset);
        if update {
            let text = serde_json::to_string_pretty(&actual).unwrap();
            let path = path_of(preset);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text + "\n").unwrap();
            continue;
        }
        match load(preset) {
            Ok(expected) => {
                for problem in golden::compare(&actual, &expected, &Tolerance::default()) {
                    failures.push(format!("{}: {problem}", preset.name()));
                }
            }
            Err(message) => failures.push(format!("{}: {message}", preset.name())),
        }
    }
    assert!(
        failures.is_empty(),
        "the analysis no longer matches its golden files:\n  {}",
        failures.join("\n  ")
    );
}

/// A golden file records what the analysis did, which could be wrong. These checks tie the
/// files to the truth: the events in a drum preset's golden file must be about the hits the
/// scene really contains, so a stale or broken file cannot hide a broken detector.
#[test]
fn the_golden_files_agree_with_the_true_hits() {
    let count = |g: &Golden, kind: &str| g.events.iter().filter(|e| e.kind == kind).count();
    let truth = |preset: Preset, kind: HitKind| {
        preset
            .build(&Options::default())
            .hits
            .iter()
            .filter(|h| h.kind == kind)
            .count()
    };
    // (preset, event kind, hit kind): one event per hit, give or take the very first hit,
    // which falls in the detector's start-up.
    for (preset, event, hit) in [
        (Preset::Kicks, "kick", HitKind::Kick),
        (Preset::Snares, "snare", HitKind::Snare),
        (Preset::Hats, "hat", HitKind::Hat),
        (Preset::DenseBass, "kick", HitKind::Kick),
        (Preset::FullBeat, "kick", HitKind::Kick),
        (Preset::FullBeat, "snare", HitKind::Snare),
    ] {
        let golden = load(preset).unwrap();
        let (found, hits) = (count(&golden, event), truth(preset, hit));
        assert!(
            found <= hits && found + 2 >= hits,
            "{}: {found} {event} events for {hits} hits",
            preset.name()
        );
    }
    // And nothing else: a kick pattern has no snares or hats, silence and a sine nothing at all.
    let kicks = load(Preset::Kicks).unwrap();
    assert_eq!((count(&kicks, "snare"), count(&kicks, "hat")), (0, 0));
    for quiet in [Preset::Silence, Preset::Sine] {
        assert!(load(quiet).unwrap().events.is_empty(), "{}", quiet.name());
    }
    assert_eq!(
        load(Preset::Silence).unwrap().silent_frames,
        load(Preset::Silence).unwrap().frames
    );
}

#[test]
fn analysis_is_deterministic() {
    let (a, _) = analysed(Preset::FullBeat);
    let (b, _) = analysed(Preset::FullBeat);
    assert_eq!(a, b);
}
