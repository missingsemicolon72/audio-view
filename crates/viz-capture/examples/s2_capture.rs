//! Spike S2 (CLAUDE.md §12, M0): capture the system mix or one app and print its level.
//!
//! Only levels (RMS and peak) are computed; no samples are stored, written or logged (G1).
//! Loopback in shared mode only, never the microphone (G2, G3).
//!
//! Examples:
//!   cargo run -p viz-capture --example s2_capture -- --source system --seconds 10
//!   cargo run -p viz-capture --example s2_capture -- --source exe:chrome.exe --seconds 20
//!   cargo run -p viz-capture --example s2_capture -- --source exe:s2_tone.exe --reattach

use std::ffi::OsStr;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};
use viz_capture::{
    CHANNELS, CaptureControl, LevelMeter, Packet, SAMPLE_RATE_HZ, Source, run_capture,
    supports_process_loopback, to_dbfs, windows_build,
};

const USAGE: &str = "\
Usage: s2_capture [options]

  --source <system|pid:N|exe:NAME>  What to capture (default system). exe: picks the root
                                    process of that executable, e.g. exe:chrome.exe
  --include-tree <on|off>           With pid/exe: include child processes (default on)
  --seconds <n>                     Stop after n seconds, 1 to 600 (default 10)
  --interval-ms <n>                 Print a level line every n ms, 50 to 5000 (default 250)
  --reattach                        With exe: when the app exits, wait for it to start again
                                    and reattach (checked about once a second)";

const DEFAULT_SECONDS: u64 = 10;
const SECONDS_RANGE: std::ops::RangeInclusive<u64> = 1..=600;
const DEFAULT_INTERVAL_MS: u64 = 250;
const INTERVAL_MS_RANGE: std::ops::RangeInclusive<u64> = 50..=5000;
/// How often the target process is checked and, when detached, looked for again (§5).
const PROCESS_POLL: Duration = Duration::from_secs(1);
/// An interval louder than this counts as "sound" in the summary, in dBFS (the §6.2 noise
/// gate starting point).
const SOUND_ABOVE_DBFS: f32 = -60.0;

enum Target {
    System,
    Pid(u32),
    Exe(String),
}

struct Options {
    target: Target,
    include_tree: bool,
    seconds: u64,
    interval: Duration,
    reattach: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        target: Target::System,
        include_tree: true,
        seconds: DEFAULT_SECONDS,
        interval: Duration::from_millis(DEFAULT_INTERVAL_MS),
        reattach: false,
    };
    let mut rest = args.into_iter();
    while let Some(flag) = rest.next() {
        let mut value = || rest.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--source" => {
                let v = value()?;
                options.target = if v == "system" {
                    Target::System
                } else if let Some(pid) = v.strip_prefix("pid:") {
                    Target::Pid(pid.parse().map_err(|_| format!("bad pid in {v:?}"))?)
                } else if let Some(exe) = v.strip_prefix("exe:") {
                    Target::Exe(exe.to_owned())
                } else {
                    return Err(format!(
                        "--source: expected system, pid:N or exe:NAME, got {v:?}"
                    ));
                };
            }
            "--include-tree" => {
                options.include_tree = match value()?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => {
                        return Err(format!("--include-tree: expected on or off, got {other:?}"));
                    }
                };
            }
            "--seconds" => {
                let n: u64 = value()?.parse().map_err(|_| "--seconds: not a number")?;
                if !SECONDS_RANGE.contains(&n) {
                    return Err(format!("--seconds must be in {SECONDS_RANGE:?}"));
                }
                options.seconds = n;
            }
            "--interval-ms" => {
                let n: u64 = value()?
                    .parse()
                    .map_err(|_| "--interval-ms: not a number")?;
                if !INTERVAL_MS_RANGE.contains(&n) {
                    return Err(format!("--interval-ms must be in {INTERVAL_MS_RANGE:?}"));
                }
                options.interval = Duration::from_millis(n);
            }
            "--reattach" => options.reattach = true,
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    if options.reattach && !matches!(options.target, Target::Exe(_)) {
        return Err("--reattach needs --source exe:NAME".to_owned());
    }
    Ok(options)
}

fn processes() -> Option<System> {
    System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()))
        .ok()
}

/// The root process of `exe`: a process with that name whose parent is not also `exe`.
fn find_root(exe: &str) -> Option<u32> {
    let system = processes()?;
    let named = |pid: Pid| {
        system
            .process(pid)
            .is_some_and(|p| p.name().eq_ignore_ascii_case(OsStr::new(exe)))
    };
    let mut roots: Vec<u32> = system
        .processes()
        .iter()
        .filter(|(pid, p)| named(**pid) && !p.parent().is_some_and(named))
        .map(|(pid, _)| pid.as_u32())
        .collect();
    roots.sort_unstable();
    roots.first().copied()
}

fn is_alive(pid: u32) -> bool {
    processes().is_some_and(|s| s.process(Pid::from_u32(pid)).is_some())
}

/// Lock-free hand-off from the capture thread to the printer (G9: no locks there).
#[derive(Default)]
struct Shared {
    frames: AtomicU64,
    packets: AtomicU64,
    silent_packets: AtomicU64,
    discontinuities: AtomicU64,
    /// RMS bits in the high half, peak bits in the low half, of the latest finished interval.
    level: AtomicU64,
    levels_published: AtomicU64,
}

#[derive(Default)]
struct Summary {
    intervals: u64,
    intervals_with_packets: u64,
    intervals_with_sound: u64,
    loudest_rms_dbfs: Option<f32>,
}

/// Starts a capture thread and prints levels until the deadline, an error, or (for an app) the
/// target exiting. Returns `Ok(true)` if the target exited.
fn capture_once(
    source: Source,
    watch_pid: Option<u32>,
    options: &Options,
    deadline: Instant,
    shared: &Arc<Shared>,
    summary: &mut Summary,
) -> Result<bool, String> {
    let control = Arc::new(CaptureControl::default());
    let frames_per_level =
        (u128::from(SAMPLE_RATE_HZ) * options.interval.as_millis() / 1000) as usize;
    let thread_control = Arc::clone(&control);
    let thread_shared = Arc::clone(shared);
    let handle = thread::Builder::new()
        .name("capture".to_owned())
        .spawn(move || {
            let mut meter = LevelMeter::default();
            let mut frames_since = 0usize;
            run_capture(source, &thread_control, |packet: Packet<'_>| {
                let s = &thread_shared;
                let frames = packet.samples.len() / CHANNELS;
                s.packets.fetch_add(1, Ordering::Relaxed);
                s.frames.fetch_add(frames as u64, Ordering::Relaxed);
                if packet.silent {
                    s.silent_packets.fetch_add(1, Ordering::Relaxed);
                }
                if packet.discontinuity {
                    s.discontinuities.fetch_add(1, Ordering::Relaxed);
                }
                meter.push(packet.samples);
                frames_since += frames;
                if frames_since >= frames_per_level {
                    let packed = (u64::from(meter.rms().to_bits()) << 32)
                        | u64::from(meter.peak().to_bits());
                    s.level.store(packed, Ordering::Relaxed);
                    s.levels_published.fetch_add(1, Ordering::Relaxed);
                    meter.reset();
                    frames_since = 0;
                }
            })
        })
        .map_err(|e| format!("could not start the capture thread: {e}"))?;

    let started = Instant::now();
    let mut last_poll = Instant::now();
    let (mut last_packets, mut last_frames, mut last_silent, mut last_published) = (
        shared.packets.load(Ordering::Relaxed),
        shared.frames.load(Ordering::Relaxed),
        shared.silent_packets.load(Ordering::Relaxed),
        shared.levels_published.load(Ordering::Relaxed),
    );
    let mut target_exited = false;
    while Instant::now() < deadline {
        thread::sleep(options.interval);
        if handle.is_finished() {
            break;
        }
        let packets = shared.packets.load(Ordering::Relaxed);
        let frames = shared.frames.load(Ordering::Relaxed);
        let silent = shared.silent_packets.load(Ordering::Relaxed);
        let published = shared.levels_published.load(Ordering::Relaxed);
        summary.intervals += 1;
        let t = started.elapsed().as_secs_f32();
        if packets == last_packets {
            println!("{t:6.2} s  no packets (nothing playing)");
        } else {
            summary.intervals_with_packets += 1;
            let packed = shared.level.load(Ordering::Relaxed);
            let rms = to_dbfs(f32::from_bits((packed >> 32) as u32));
            let peak = to_dbfs(f32::from_bits(packed as u32));
            let fresh = if published == last_published {
                " (level not updated)"
            } else {
                ""
            };
            if rms > SOUND_ABOVE_DBFS {
                summary.intervals_with_sound += 1;
            }
            summary.loudest_rms_dbfs = Some(summary.loudest_rms_dbfs.map_or(rms, |m| m.max(rms)));
            println!(
                "{t:6.2} s  frames {:6}  packets {:3} (silent-flag {:3})  rms {rms:7.1} dBFS  peak {peak:7.1} dBFS{fresh}",
                frames - last_frames,
                packets - last_packets,
                silent - last_silent,
            );
        }
        (last_packets, last_frames, last_silent, last_published) =
            (packets, frames, silent, published);

        if let Some(pid) = watch_pid
            && last_poll.elapsed() >= PROCESS_POLL
        {
            last_poll = Instant::now();
            if !is_alive(pid) {
                println!("target process {pid} exited");
                target_exited = true;
                break;
            }
        }
    }
    control.stop.store(true, Ordering::Relaxed);
    match handle.join() {
        Ok(Ok(_)) => Ok(target_exited),
        Ok(Err(error)) => Err(format!("capture failed: {error}")),
        Err(_) => Err("the capture thread panicked".to_owned()),
    }
}

fn main() -> ExitCode {
    let options = match parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let build = windows_build();
    println!(
        "Windows build {build}; per-app capture supported: {}",
        supports_process_loopback(build)
    );

    let deadline = Instant::now() + Duration::from_secs(options.seconds);
    let shared = Arc::new(Shared::default());
    let mut summary = Summary::default();
    let mut attachments = 0u32;
    while Instant::now() < deadline {
        let (source, watch_pid) = match &options.target {
            Target::System => (Source::SystemMix, None),
            Target::Pid(pid) => (
                Source::Application {
                    pid: *pid,
                    include_tree: options.include_tree,
                },
                Some(*pid),
            ),
            Target::Exe(exe) => match find_root(exe) {
                Some(pid) => (
                    Source::Application {
                        pid,
                        include_tree: options.include_tree,
                    },
                    Some(pid),
                ),
                None if options.reattach => {
                    println!("waiting for {exe} to start ...");
                    thread::sleep(
                        PROCESS_POLL.min(deadline.saturating_duration_since(Instant::now())),
                    );
                    continue;
                }
                None => {
                    eprintln!("error: no running process named {exe}");
                    return ExitCode::FAILURE;
                }
            },
        };
        attachments += 1;
        println!("attached ({attachments}): {source:?}");
        match capture_once(source, watch_pid, &options, deadline, &shared, &mut summary) {
            Ok(true) if options.reattach => continue,
            Ok(_) => break,
            Err(message) => {
                eprintln!("error: {message}");
                return ExitCode::FAILURE;
            }
        }
    }

    println!(
        "summary: attachments {attachments}, intervals {}, with packets {}, with sound (> {SOUND_ABOVE_DBFS} dBFS) {}, loudest rms {}, frames {}, packets {}, silent-flag packets {}, discontinuities {}",
        summary.intervals,
        summary.intervals_with_packets,
        summary.intervals_with_sound,
        summary
            .loudest_rms_dbfs
            .map_or("n/a".to_owned(), |d| format!("{d:.1} dBFS")),
        shared.frames.load(Ordering::Relaxed),
        shared.packets.load(Ordering::Relaxed),
        shared.silent_packets.load(Ordering::Relaxed),
        shared.discontinuities.load(Ordering::Relaxed),
    );
    ExitCode::SUCCESS
}
