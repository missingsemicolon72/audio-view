//! The real `viz-cli` program, run as a user would run it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn viz_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_viz-cli"))
        .args(args)
        .output()
        .unwrap()
}

/// A fresh scratch folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("viz-cli-e2e-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn synth_then_analyze_finds_the_kicks() {
    let dir = scratch("kicks");
    let (wav, truth, features) = (
        dir.join("kicks.wav"),
        dir.join("kicks.truth.json"),
        dir.join("features.json"),
    );

    let made = viz_cli(&[
        "synth",
        "kicks",
        "--out",
        path(&wav),
        "--seconds",
        "6",
        "--bpm",
        "120",
        "--truth",
        path(&truth),
    ]);
    assert!(made.status.success(), "{}", text(&made.stderr));
    assert!(
        text(&made.stdout).contains("12 hits"),
        "{}",
        text(&made.stdout)
    );
    let truth: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&truth).unwrap()).unwrap();
    assert_eq!(truth["sampleRateHz"], 48_000);
    assert_eq!(truth["hits"].as_array().map(Vec::len), Some(12));
    assert_eq!(truth["hits"][1]["kind"], "kick");
    assert_eq!(truth["hits"][1]["t"], 0.5);

    let analysed = viz_cli(&["analyze", path(&wav), "--out", path(&features)]);
    assert!(analysed.status.success(), "{}", text(&analysed.stderr));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&features).unwrap()).unwrap();
    assert_eq!(
        json["source"]["file"], "kicks.wav",
        "only the file name, not its folder"
    );
    assert_eq!(json["source"]["sampleRateHz"], 48_000);
    let frames = json["frames"].as_array().unwrap();
    assert!(frames.len() > 340, "{} frames", frames.len());
    let kicks = frames.iter().filter(|f| f["onset"]["kick"] == true).count();
    assert!((10..=12).contains(&kicks), "{kicks} kick events");
    let summary = text(&analysed.stdout);
    assert!(
        summary.contains("kicks") && summary.contains("0 snares, 0 hats"),
        "{summary}"
    );

    // The same input gives the same files, byte for byte.
    let again = dir.join("again.json");
    assert!(
        viz_cli(&["analyze", path(&wav), "--out", path(&again)])
            .status
            .success()
    );
    assert_eq!(
        std::fs::read(&features).unwrap(),
        std::fs::read(&again).unwrap()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bad_input_is_reported_with_a_message_and_a_failing_exit_code() {
    let dir = scratch("errors");
    let out = dir.join("x.wav");

    let too_long = viz_cli(&["synth", "kicks", "--out", path(&out), "--seconds", "0"]);
    assert!(!too_long.status.success());
    assert!(
        text(&too_long.stderr).contains("--seconds"),
        "{}",
        text(&too_long.stderr)
    );
    assert!(!out.exists(), "nothing is written for a bad request");

    let unknown = viz_cli(&["synth", "polka", "--out", path(&out)]);
    assert!(!unknown.status.success());

    let missing = viz_cli(&[
        "analyze",
        path(&dir.join("nope.wav")),
        "--out",
        path(&dir.join("f.json")),
    ]);
    assert!(!missing.status.success());
    assert!(
        text(&missing.stderr).contains("could not read"),
        "{}",
        text(&missing.stderr)
    );

    // Too short to fill one analysis window.
    let short = dir.join("short.wav");
    viz_cli::wav::write_mono(&short, &vec![0.1; 1_000], 48_000).unwrap();
    let too_short = viz_cli(&["analyze", path(&short), "--out", path(&dir.join("f.json"))]);
    assert!(!too_short.status.success());
    assert!(
        text(&too_short.stderr).contains("too short"),
        "{}",
        text(&too_short.stderr)
    );
    assert!(!dir.join("f.json").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn help_lists_both_commands() {
    let help = viz_cli(&["--help"]);
    assert!(help.status.success());
    let help = text(&help.stdout);
    assert!(help.contains("synth") && help.contains("analyze"), "{help}");
    let synth_help = text(&viz_cli(&["synth", "--help"]).stdout);
    assert!(
        synth_help.contains("full-beat") && synth_help.contains("dense-bass"),
        "{synth_help}"
    );
}
