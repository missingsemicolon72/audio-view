//! `viz-cli`: make synthetic test signals and analyse WAV files offline (CLAUDE.md §10).
//!
//!   viz-cli synth <preset> --out out/x.wav [--seconds 12] [--bpm 120] [--truth out/x.truth.json]
//!   viz-cli analyze <file.wav> --out out/features.json
//!
//! `synth` writes deterministic audio made from formulas. `analyze` reads a WAV file you name,
//! runs it through the same pipeline as the app, and writes features only, never audio (G1).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Serialize;
use viz_cli::analyze::{self, Source};
use viz_cli::decode;
use viz_cli::golden;
use viz_cli::presets::{Options, Preset};
use viz_cli::wav;
use viz_dsp::scenes::{self, Hit};

#[derive(Parser)]
#[command(name = "viz-cli", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write a synthetic test signal as a mono 48 kHz WAV file
    Synth {
        /// Which signal to make
        preset: Preset,
        /// Where to write the WAV file
        #[arg(long)]
        out: PathBuf,
        /// Length in seconds, 1 to 600
        #[arg(long, default_value_t = Options::default().seconds)]
        seconds: f32,
        /// Tempo in beats per minute, 40 to 240
        #[arg(long, default_value_t = Options::default().bpm)]
        bpm: f32,
        /// Pitch of the sine preset, in Hz
        #[arg(long, default_value_t = Options::default().hz)]
        hz: f32,
        /// Peak amplitude of the sine preset, linear
        #[arg(long, default_value_t = Options::default().amplitude)]
        amplitude: f32,
        /// Also write the true hit times as JSON
        #[arg(long)]
        truth: Option<PathBuf>,
    },
    /// Analyse a WAV file the way the app does and write the feature frames as JSON
    Analyze {
        /// An audio file: wav, mp3, m4a (AAC), flac or ogg. Channels are averaged to mono and
        /// the file's own sample rate is kept.
        file: PathBuf,
        /// Where to write the JSON
        #[arg(long)]
        out: PathBuf,
    },
}

/// The true hits of a synthetic signal, for checking an analysis against.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Truth {
    sample_rate_hz: u32,
    hits: Vec<TruthHit>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TruthHit {
    at_sample: usize,
    t: f64,
    kind: &'static str,
}

fn truth_of(hits: &[Hit]) -> Truth {
    let rate = scenes::SAMPLE_RATE_HZ;
    Truth {
        sample_rate_hz: rate as u32,
        hits: hits
            .iter()
            .map(|h| TruthHit {
                at_sample: h.at_sample,
                t: h.at_sample as f64 / f64::from(rate),
                kind: h.kind.name(),
            })
            .collect(),
    }
}

fn synth(preset: Preset, out: &Path, options: &Options, truth: Option<&Path>) -> Result<()> {
    options.validate().map_err(anyhow::Error::msg)?;
    let scene = preset.build(options);
    let rate = scenes::SAMPLE_RATE_HZ as u32;
    wav::write_mono(out, &scene.signal, rate)?;
    println!(
        "wrote {}: {} for {} s at {rate} Hz, {} hits",
        out.display(),
        preset.name(),
        options.seconds,
        scene.hits.len()
    );
    if let Some(path) = truth {
        let json = serde_json::to_string_pretty(&truth_of(&scene.hits))?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json)
            .with_context(|| format!("could not write {}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn analyze(file: &Path, out: &Path) -> Result<()> {
    let decoded =
        decode::read_mono(file).with_context(|| format!("could not read {}", file.display()))?;
    if decoded.skipped_packets > 0 {
        eprintln!(
            "warning: {} packets could not be decoded and were skipped",
            decoded.skipped_packets
        );
    }
    let audio = decoded.audio;
    let frames = analyze::analyze(&audio.samples, audio.sample_rate_hz)
        .context("this file cannot be analysed")?;
    if frames.is_empty() {
        bail!(
            "{} is too short to analyse: it needs at least {} ms of audio",
            file.display(),
            2048 * 1000 / audio.sample_rate_hz
        );
    }
    let source = Source {
        file: file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        sample_rate_hz: audio.sample_rate_hz,
        seconds: audio.seconds(),
    };
    analyze::write_features(out, &source, &frames)?;
    let summary = golden::summarize("", audio.seconds() as f32, 0.0, &frames);
    let count = |kind: &str| summary.events.iter().filter(|e| e.kind == kind).count();
    println!(
        "wrote {}: {} frames from {:.1} s, {} silent; events: {} kicks, {} snares, {} hats",
        out.display(),
        frames.len(),
        audio.seconds(),
        summary.silent_frames,
        count("kick"),
        count("snare"),
        count("hat"),
    );
    Ok(())
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Synth {
            preset,
            out,
            seconds,
            bpm,
            hz,
            amplitude,
            truth,
        } => synth(
            preset,
            &out,
            &Options {
                seconds,
                bpm,
                hz,
                amplitude,
            },
            truth.as_deref(),
        ),
        Command::Analyze { file, out } => analyze(&file, &out),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
