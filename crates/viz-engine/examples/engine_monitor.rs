//! Runs the engine on real loopback audio and prints, once per second, what came out:
//! frames, silent fill-in frames, drops, device restarts, latency, and the latest levels.
//! Prints levels and band energies only, never sample values (G1).
//!
//! cargo run -p viz-engine --example engine_monitor -- [--seconds N] [--pid N]

use std::process::ExitCode;
use std::time::{Duration, Instant};

use viz_capture::Source;
use viz_dsp::to_dbfs;
use viz_engine::{Engine, EngineConfig, EngineStats};
use viz_features::FeatureFrame;

const DEFAULT_SECONDS: u64 = 20;
const REPORT_EVERY: Duration = Duration::from_secs(1);

fn parse_args() -> Result<(u64, Source), String> {
    let mut seconds = DEFAULT_SECONDS;
    let mut source = Source::SystemMix;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--seconds" => {
                seconds = value()?
                    .parse()
                    .map_err(|_| "--seconds needs a whole number")?;
            }
            "--pid" => {
                let pid = value()?.parse().map_err(|_| "--pid needs a process id")?;
                source = Source::Application {
                    pid,
                    include_tree: true,
                };
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok((seconds, source))
}

fn bar(value: f32) -> String {
    const WIDTH: usize = 8;
    let filled = ((value.clamp(0.0, 1.0) * WIDTH as f32).round()) as usize;
    format!("{}{}", "#".repeat(filled), ".".repeat(WIDTH - filled))
}

fn report(second: u64, received: u64, last: Option<&FeatureFrame>, s: &EngineStats) {
    let level = match last {
        Some(f) if !f.level.silent => format!("rms {:6.1} dBFS", to_dbfs(f.level.rms)),
        Some(_) => "silent".to_owned(),
        None => "no frames".to_owned(),
    };
    let bands = last.map_or(String::new(), |f| {
        f.bands
            .iter()
            .map(|&b| bar(b))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let latency = s.latency.map_or("-".to_owned(), |l| {
        format!(
            "p50 {:.1} p95 {:.1} max {:.1} ms",
            l.p50_ms, l.p95_ms, l.max_ms
        )
    });
    println!(
        "{second:3}s  frames/s {received:3}  gap {:5}  dropped pkt {} frm {}  restarts {}  errors {}  latency {latency}  {level}  {bands}",
        s.gap_frames, s.dropped_packets, s.dropped_frames, s.restarts, s.capture_errors,
    );
}

fn main() -> ExitCode {
    let (seconds, source) = match parse_args() {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let config = EngineConfig {
        source,
        ..EngineConfig::default()
    };
    let (engine, frames) = match Engine::start(config) {
        Ok(started) => started,
        Err(error) => {
            eprintln!("could not start the engine: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("capturing {source:?} for {seconds} s (bands: sub bass low-mid mid high-mid treble)");

    let end = Instant::now() + Duration::from_secs(seconds);
    let mut next_report = Instant::now() + REPORT_EVERY;
    let mut second = 0;
    let mut received = 0u64;
    let mut last = None;
    while Instant::now() < end {
        let wait = next_report.saturating_duration_since(Instant::now());
        if let Ok(frame) = frames.recv_timeout(wait) {
            received += 1;
            last = Some(frame);
        }
        if Instant::now() >= next_report {
            second += 1;
            report(second, received, last.as_ref(), &engine.stats());
            received = 0;
            next_report += REPORT_EVERY;
        }
    }

    let stats = engine.stop();
    println!("final: {stats:?}");
    ExitCode::SUCCESS
}
