//! Command-line options of the overlay (spike S1 in M0, the M1 vertical slice since).
//!
//! Every run that opens a transparent, topmost window must exit on its own (G17), so
//! `--auto-exit-seconds` has a default and cannot be switched off.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use viz_capture::{ClickConfig, MAX_CLICK_AMPLITUDE};

use crate::control::VISUAL_DELAY_RANGE_MS;

/// Allowed `--click-amplitude`: quiet enough to be safe, loud enough to measure.
const CLICK_AMPLITUDE_RANGE: std::ops::RangeInclusive<f32> = 0.005..=MAX_CLICK_AMPLITUDE;

/// Auto-exit delay used when `--auto-exit-seconds` is not given (G17). Seconds.
pub const DEFAULT_AUTO_EXIT_SECONDS: u64 = 30;

pub const USAGE: &str = "\
Usage: audioview [options]

  --auto-exit-seconds <n>      Quit after n seconds, n >= 1 (default 30; cannot be disabled)
  --monitor <index>            Monitor to cover, 0-based in the order Windows lists them
                               (default: the primary monitor)
  --size <W>x<H>               Use a window of this size in logical pixels instead of covering
                               the whole monitor
  --offset <X>,<Y>             With --size: position from the monitor's top-left corner,
                               logical pixels (default 0,0)
  --click-through <on|off>     Initial click-through state (default on)
  --toggle-every-seconds <n>   Self-test: flip click-through every n seconds (n >= 1)
  --stats-file <path>          Write a JSON run report to this file on exit
  --render <bass|pattern|blank>
                               Draw the bass visual (default), the S1 test pattern, or nothing
  --source <live|timeline>     Frames from the audio engine (default) or from a built-in
                               synthetic kick timeline (no audio capture)
  --pixel-probe                Dev check: read back the overlay's own pixels (never the
                               desktop) and put brightness statistics in the run report
  --hud <on|off>               Start with the debug HUD shown (default on) or hidden
  --flash-limiter <on|off>     DEV TEST ONLY. The photosensitivity limiter (at most 3 flashes
                               a second, guardrail G15) is on by default. `off` draws the glow
                               without it for this run: the HUD says so on its first line, and
                               the limiter keeps counting what it would have held back. Fast
                               beats then flash more than 3 times a second. Never leave it off
  --snapshot-dir <path>        Dev check: save PNG pictures of the overlay's own canvases
                               (bass glow and HUD over a dark stand-in background, never the
                               desktop) into this folder
  --toggle-hud-every-seconds <n>
                               Self-test: flip the HUD every n seconds (n >= 1)
  --control <on|off>           Open the control window (default on). Closing it quits the app.
  --visual-delay-ms <n>        Initial visual delay, 0 to 500 ms (default 0)
  --delay-self-test            Self-test: the control window moves its own slider through
                               250, 500 and 0 ms, 4 s each (needs the control window)
  --calibrate                  AUDIBLE: play a low thump once a second on the default output
                               while the overlay glows on it, to set the visual delay by ear
                               and eye (needs the live source and the control window)
  --click-amplitude <a>        With --calibrate: peak level of the thump, linear, 0.005 to
                               0.2 (default 0.08, about -22 dBFS)
  --help                       Show this help

GPU diagnostics (spike S1):
  --render-scale-percent <n>   Canvas buffer size as a percentage of device pixels,
                               10 to 100 (default 100); the browser scales it up

IPC test (spike S3): stream synthetic frames from Rust to the page and time their arrival:
  --ipc-test <json|raw>        Wire format of the frames (default: no test)
  --ipc-hz <n>                 Frames per second, 1 to 240 (default 60)
  --ipc-seconds <n>            Test length, 1 to 600 (default 60); --auto-exit-seconds must
                               be at least this plus 8
  --ipc-floats <n>             f32 values per frame, 1 to 10000 (default 370, about one
                               FeatureFrame)

Unless --ipc-test or --source timeline is given, the overlay captures the system mix and
streams FeatureFrames to the page (levels and spectra only; no audio is recorded).

While running: Ctrl+Alt+Shift+O toggles click-through, Ctrl+Alt+Shift+H shows or hides the
HUD, Ctrl+Alt+Shift+Q quits.";

/// What the page draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Render {
    /// The M1 bass-reactive visual.
    Bass,
    /// The S1 test pattern.
    Pattern,
    /// Clear to transparent every frame and draw nothing (GPU diagnostic).
    Blank,
}

impl Render {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bass => "bass",
            Self::Pattern => "pattern",
            Self::Blank => "blank",
        }
    }
}

/// Where the page's FeatureFrames come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSource {
    /// The audio engine, capturing the system mix.
    Live,
    /// The page's built-in synthetic kick timeline; no audio is captured.
    Timeline,
}

impl FrameSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Timeline => "timeline",
        }
    }
}

/// Smallest and largest allowed `--render-scale-percent`.
pub const RENDER_SCALE_PERCENT_RANGE: std::ops::RangeInclusive<u32> = 10..=100;

/// Wire format of the S3 IPC test frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcMode {
    /// A JSON object `{seq, tSendMs, data}`.
    Json,
    /// Little-endian bytes: u32 seq, u32 zero, f64 send time in ms, then the f32 values.
    Raw,
}

impl IpcMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Raw => "raw",
        }
    }
}

/// Settings of the S3 IPC test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpcTest {
    pub mode: IpcMode,
    /// Frames per second.
    pub hz: u32,
    /// Test length in seconds.
    pub seconds: u32,
    /// f32 values per frame.
    pub floats: u32,
}

pub const IPC_DEFAULT_HZ: u32 = 60;
pub const IPC_HZ_RANGE: std::ops::RangeInclusive<u32> = 1..=240;
pub const IPC_DEFAULT_SECONDS: u32 = 60;
pub const IPC_SECONDS_RANGE: std::ops::RangeInclusive<u32> = 1..=600;
/// Roughly the number of numeric fields in the §4.3 FeatureFrame (6 bands, 6 band onsets,
/// 64 spectrum bins, 256 waveform samples, 12 chroma bins and about 26 scalars).
pub const IPC_DEFAULT_FLOATS: u32 = 370;
pub const IPC_FLOATS_RANGE: std::ops::RangeInclusive<u32> = 1..=10_000;
/// Time the page needs after the IPC test to send its final report (it reports every 5 s),
/// in seconds. `--auto-exit-seconds` must leave at least this much.
pub const IPC_REPORT_MARGIN_SECONDS: u64 = 8;

/// Parsed command line.
#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    /// How long the app runs before it quits by itself.
    pub auto_exit: Duration,
    /// Index into the monitor list, or `None` for the primary monitor.
    pub monitor: Option<usize>,
    /// Window size in logical pixels, or `None` to cover the whole monitor.
    pub size: Option<(u32, u32)>,
    /// Offset from the monitor's top-left corner in logical pixels. Used with `size`.
    pub offset: (i32, i32),
    /// Whether mouse events pass through the overlay at startup.
    pub click_through: bool,
    /// Self-test interval for flipping click-through, or `None` for never.
    pub toggle_every: Option<Duration>,
    /// Where to write the JSON run report on exit.
    pub stats_file: Option<PathBuf>,
    /// What the page draws.
    pub render: Render,
    /// Where the page's frames come from.
    pub source: FrameSource,
    /// Read back the overlay's own pixels for the run report.
    pub pixel_probe: bool,
    /// Whether the debug HUD is shown at startup.
    pub hud: bool,
    /// Whether the glow goes through the photosensitivity limiter (G15). Only a dev test turns
    /// this off (`--flash-limiter off`); it is never persisted and always starts on.
    pub flash_limiter: bool,
    /// Where the page may save pictures of its own canvases, if anywhere.
    pub snapshot_dir: Option<PathBuf>,
    /// Self-test interval for flipping the HUD, or `None` for never.
    pub toggle_hud_every: Option<Duration>,
    /// Whether to open the control window.
    pub control: bool,
    /// Visual delay at startup, milliseconds.
    pub visual_delay_ms: u32,
    /// Self-test: the control window sweeps its own slider.
    pub delay_self_test: bool,
    /// Play the calibration click track (audible).
    pub calibrate: bool,
    /// Peak amplitude of the click track, linear.
    pub click_amplitude: f32,
    /// Canvas buffer size as a percentage of device pixels.
    pub render_scale_percent: u32,
    /// The S3 IPC test to run, if any.
    pub ipc_test: Option<IpcTest>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            auto_exit: Duration::from_secs(DEFAULT_AUTO_EXIT_SECONDS),
            monitor: None,
            size: None,
            offset: (0, 0),
            click_through: true,
            toggle_every: None,
            stats_file: None,
            render: Render::Bass,
            source: FrameSource::Live,
            pixel_probe: false,
            hud: true,
            flash_limiter: true,
            snapshot_dir: None,
            toggle_hud_every: None,
            control: true,
            visual_delay_ms: 0,
            delay_self_test: false,
            calibrate: false,
            click_amplitude: ClickConfig::default().amplitude,
            render_scale_percent: 100,
            ipc_test: None,
        }
    }
}

/// Why the command line could not be used.
#[derive(Debug, PartialEq, Eq)]
pub enum ArgsError {
    /// `--help` was requested; not a failure.
    Help,
    /// An option was unknown, missing its value, or had a bad value.
    Invalid(String),
}

impl fmt::Display for ArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Help => f.write_str("help requested"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ArgsError {}

fn invalid(message: impl Into<String>) -> ArgsError {
    ArgsError::Invalid(message.into())
}

fn value(flag: &str, next: Option<String>) -> Result<String, ArgsError> {
    next.ok_or_else(|| invalid(format!("{flag} needs a value")))
}

fn number<T: FromStr>(flag: &str, next: Option<String>) -> Result<T, ArgsError> {
    let text = value(flag, next)?;
    text.parse()
        .map_err(|_| invalid(format!("{flag}: {text:?} is not a valid number")))
}

fn seconds(flag: &str, next: Option<String>) -> Result<Duration, ArgsError> {
    let n: u64 = number(flag, next)?;
    if n == 0 {
        return Err(invalid(format!("{flag} must be at least 1")));
    }
    Ok(Duration::from_secs(n))
}

fn pair<T: FromStr>(
    flag: &str,
    next: Option<String>,
    separator: char,
) -> Result<(T, T), ArgsError> {
    let text = value(flag, next)?;
    let bad = || {
        invalid(format!(
            "{flag}: expected two numbers like 10{separator}20, got {text:?}"
        ))
    };
    let (a, b) = text.split_once(separator).ok_or_else(bad)?;
    Ok((a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?))
}

fn in_range(
    flag: &str,
    next: Option<String>,
    range: std::ops::RangeInclusive<u32>,
) -> Result<u32, ArgsError> {
    let n: u32 = number(flag, next)?;
    if !range.contains(&n) {
        return Err(invalid(format!(
            "{flag} must be between {} and {}",
            range.start(),
            range.end()
        )));
    }
    Ok(n)
}

/// Parses the arguments after the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Args, ArgsError> {
    let mut out = Args::default();
    let mut ipc_mode: Option<IpcMode> = None;
    let mut ipc = IpcTest {
        mode: IpcMode::Json,
        hz: IPC_DEFAULT_HZ,
        seconds: IPC_DEFAULT_SECONDS,
        floats: IPC_DEFAULT_FLOATS,
    };
    let mut ipc_tuned = false;
    let mut click_tuned = false;
    let mut rest = args.into_iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--help" | "-h" => return Err(ArgsError::Help),
            "--auto-exit-seconds" => out.auto_exit = seconds(&flag, rest.next())?,
            "--monitor" => out.monitor = Some(number(&flag, rest.next())?),
            "--size" => {
                let (w, h): (u32, u32) = pair(&flag, rest.next(), 'x')?;
                if w == 0 || h == 0 {
                    return Err(invalid("--size: width and height must be at least 1"));
                }
                out.size = Some((w, h));
            }
            "--offset" => out.offset = pair(&flag, rest.next(), ',')?,
            "--click-through" => {
                out.click_through = match value(&flag, rest.next())?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected on or off, got {other:?}"
                        )));
                    }
                };
            }
            "--toggle-every-seconds" => out.toggle_every = Some(seconds(&flag, rest.next())?),
            "--stats-file" => out.stats_file = Some(PathBuf::from(value(&flag, rest.next())?)),
            "--render" => {
                out.render = match value(&flag, rest.next())?.as_str() {
                    "bass" => Render::Bass,
                    "pattern" => Render::Pattern,
                    "blank" => Render::Blank,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected bass, pattern or blank, got {other:?}"
                        )));
                    }
                };
            }
            "--source" => {
                out.source = match value(&flag, rest.next())?.as_str() {
                    "live" => FrameSource::Live,
                    "timeline" => FrameSource::Timeline,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected live or timeline, got {other:?}"
                        )));
                    }
                };
            }
            "--pixel-probe" => out.pixel_probe = true,
            "--hud" => {
                out.hud = match value(&flag, rest.next())?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected on or off, got {other:?}"
                        )));
                    }
                };
            }
            "--flash-limiter" => {
                out.flash_limiter = match value(&flag, rest.next())?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected on or off, got {other:?}"
                        )));
                    }
                };
            }
            "--snapshot-dir" => {
                out.snapshot_dir = Some(PathBuf::from(value(&flag, rest.next())?));
            }
            "--toggle-hud-every-seconds" => {
                out.toggle_hud_every = Some(seconds(&flag, rest.next())?)
            }
            "--control" => {
                out.control = match value(&flag, rest.next())?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected on or off, got {other:?}"
                        )));
                    }
                };
            }
            "--visual-delay-ms" => {
                out.visual_delay_ms = in_range(&flag, rest.next(), VISUAL_DELAY_RANGE_MS)?;
            }
            "--delay-self-test" => out.delay_self_test = true,
            "--calibrate" => out.calibrate = true,
            "--click-amplitude" => {
                let a: f32 = number(&flag, rest.next())?;
                if !CLICK_AMPLITUDE_RANGE.contains(&a) {
                    return Err(invalid(format!(
                        "{flag} must be between {} and {}",
                        CLICK_AMPLITUDE_RANGE.start(),
                        CLICK_AMPLITUDE_RANGE.end()
                    )));
                }
                out.click_amplitude = a;
                click_tuned = true;
            }
            "--render-scale-percent" => {
                let n: u32 = number(&flag, rest.next())?;
                if !RENDER_SCALE_PERCENT_RANGE.contains(&n) {
                    return Err(invalid(format!(
                        "{flag} must be between {} and {}",
                        RENDER_SCALE_PERCENT_RANGE.start(),
                        RENDER_SCALE_PERCENT_RANGE.end()
                    )));
                }
                out.render_scale_percent = n;
            }
            "--ipc-test" => {
                ipc_mode = Some(match value(&flag, rest.next())?.as_str() {
                    "json" => IpcMode::Json,
                    "raw" => IpcMode::Raw,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected json or raw, got {other:?}"
                        )));
                    }
                });
            }
            "--ipc-hz" => {
                ipc.hz = in_range(&flag, rest.next(), IPC_HZ_RANGE)?;
                ipc_tuned = true;
            }
            "--ipc-seconds" => {
                ipc.seconds = in_range(&flag, rest.next(), IPC_SECONDS_RANGE)?;
                ipc_tuned = true;
            }
            "--ipc-floats" => {
                ipc.floats = in_range(&flag, rest.next(), IPC_FLOATS_RANGE)?;
                ipc_tuned = true;
            }
            other => return Err(invalid(format!("unknown option {other:?}"))),
        }
    }
    if out.delay_self_test && !out.control {
        return Err(invalid(
            "--delay-self-test needs the control window (--control on)",
        ));
    }
    if click_tuned && !out.calibrate {
        return Err(invalid("--click-amplitude needs --calibrate"));
    }
    if out.calibrate {
        if !out.control {
            return Err(invalid(
                "--calibrate needs the control window (--control on)",
            ));
        }
        if out.source != FrameSource::Live {
            return Err(invalid("--calibrate needs the live source (--source live)"));
        }
        if ipc_mode.is_some() {
            return Err(invalid("--calibrate cannot run together with --ipc-test"));
        }
    }
    match ipc_mode {
        Some(mode) => {
            let needed = u64::from(ipc.seconds) + IPC_REPORT_MARGIN_SECONDS;
            if out.auto_exit.as_secs() < needed {
                return Err(invalid(format!(
                    "--auto-exit-seconds must be at least {needed} for a {} s IPC test",
                    ipc.seconds
                )));
            }
            out.ipc_test = Some(IpcTest { mode, ..ipc });
        }
        None if ipc_tuned => {
            return Err(invalid(
                "--ipc-hz, --ipc-seconds and --ipc-floats need --ipc-test",
            ));
        }
        None => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Args, ArgsError> {
        parse(args.iter().map(|a| (*a).to_owned()))
    }

    fn message(args: &[&str]) -> String {
        match parse_strs(args) {
            Err(ArgsError::Invalid(m)) => m,
            other => panic!("expected an Invalid error, got {other:?}"),
        }
    }

    #[test]
    fn no_arguments_gives_safe_defaults() {
        let args = parse_strs(&[]).unwrap();
        assert_eq!(args, Args::default());
        assert_eq!(args.auto_exit, Duration::from_secs(30));
        assert!(args.click_through, "click-through must default to on (G16)");
        assert_eq!(args.monitor, None);
        assert_eq!(args.size, None);
    }

    #[test]
    fn parses_every_option() {
        let args = parse_strs(&[
            "--auto-exit-seconds",
            "45",
            "--monitor",
            "1",
            "--size",
            "640x360",
            "--offset",
            "-20,30",
            "--click-through",
            "off",
            "--toggle-every-seconds",
            "5",
            "--stats-file",
            "out/run.json",
        ])
        .unwrap();
        assert_eq!(args.auto_exit, Duration::from_secs(45));
        assert_eq!(args.monitor, Some(1));
        assert_eq!(args.size, Some((640, 360)));
        assert_eq!(args.offset, (-20, 30));
        assert!(!args.click_through);
        assert_eq!(args.toggle_every, Some(Duration::from_secs(5)));
        assert_eq!(args.stats_file, Some(PathBuf::from("out/run.json")));
    }

    #[test]
    fn parses_the_ipc_test_options() {
        assert_eq!(parse_strs(&[]).unwrap().ipc_test, None);
        let args = parse_strs(&[
            "--ipc-test",
            "raw",
            "--ipc-hz",
            "120",
            "--ipc-seconds",
            "20",
            "--ipc-floats",
            "200",
            "--auto-exit-seconds",
            "28",
        ])
        .unwrap();
        assert_eq!(
            args.ipc_test,
            Some(IpcTest {
                mode: IpcMode::Raw,
                hz: 120,
                seconds: 20,
                floats: 200
            })
        );
        let defaults = parse_strs(&["--ipc-test", "json", "--auto-exit-seconds", "68"]).unwrap();
        assert_eq!(
            defaults.ipc_test,
            Some(IpcTest {
                mode: IpcMode::Json,
                hz: 60,
                seconds: 60,
                floats: 370
            })
        );
    }

    #[test]
    fn ipc_test_must_fit_inside_the_auto_exit() {
        assert!(message(&["--ipc-test", "json"]).contains("at least 68"));
        assert!(
            message(&[
                "--ipc-test",
                "json",
                "--ipc-seconds",
                "10",
                "--auto-exit-seconds",
                "17"
            ])
            .contains("at least 18")
        );
        assert!(
            parse_strs(&[
                "--ipc-test",
                "json",
                "--ipc-seconds",
                "10",
                "--auto-exit-seconds",
                "18"
            ])
            .is_ok()
        );
    }

    #[test]
    fn rejects_bad_ipc_options() {
        assert!(message(&["--ipc-test", "xml"]).contains("json or raw"));
        assert!(message(&["--ipc-hz", "60"]).contains("need --ipc-test"));
        assert!(message(&["--ipc-test", "raw", "--ipc-hz", "0"]).contains("between 1 and 240"));
        assert!(
            message(&["--ipc-test", "raw", "--ipc-floats", "20000"])
                .contains("between 1 and 10000")
        );
    }

    #[test]
    fn parses_the_render_and_source_options() {
        let defaults = parse_strs(&[]).unwrap();
        assert_eq!(defaults.render, Render::Bass);
        assert_eq!(defaults.source, FrameSource::Live);
        assert!(!defaults.pixel_probe);
        let args = parse_strs(&[
            "--render",
            "pattern",
            "--source",
            "timeline",
            "--pixel-probe",
        ])
        .unwrap();
        assert_eq!(args.render, Render::Pattern);
        assert_eq!(args.source, FrameSource::Timeline);
        assert!(args.pixel_probe);
        assert!(message(&["--source", "mic"]).contains("live or timeline"));
    }

    #[test]
    fn parses_the_hud_options() {
        let defaults = parse_strs(&[]).unwrap();
        assert!(defaults.hud);
        assert_eq!(defaults.snapshot_dir, None);
        assert_eq!(defaults.toggle_hud_every, None);
        let args = parse_strs(&[
            "--hud",
            "off",
            "--snapshot-dir",
            "out/shots",
            "--toggle-hud-every-seconds",
            "4",
        ])
        .unwrap();
        assert!(!args.hud);
        assert_eq!(args.snapshot_dir, Some(PathBuf::from("out/shots")));
        assert_eq!(args.toggle_hud_every, Some(Duration::from_secs(4)));
        assert!(message(&["--hud", "maybe"]).contains("on or off"));
        assert!(message(&["--toggle-hud-every-seconds", "0"]).contains("at least 1"));
        assert!(message(&["--snapshot-dir"]).contains("needs a value"));
    }

    #[test]
    fn the_flash_limiter_is_on_unless_a_dev_test_says_off() {
        // G15: never off by default, and only an explicit value turns it off.
        assert!(parse_strs(&[]).unwrap().flash_limiter);
        assert!(Args::default().flash_limiter);
        assert!(
            parse_strs(&["--flash-limiter", "on"])
                .unwrap()
                .flash_limiter
        );
        assert!(
            !parse_strs(&["--flash-limiter", "off"])
                .unwrap()
                .flash_limiter
        );
        assert!(message(&["--flash-limiter", "maybe"]).contains("on or off"));
        assert!(message(&["--flash-limiter"]).contains("needs a value"));
        // The last one given wins, as for the other on/off options.
        let last = parse_strs(&["--flash-limiter", "off", "--flash-limiter", "on"]).unwrap();
        assert!(last.flash_limiter);
    }

    #[test]
    fn parses_the_control_options() {
        let defaults = parse_strs(&[]).unwrap();
        assert!(defaults.control);
        assert_eq!(defaults.visual_delay_ms, 0);
        assert!(!defaults.delay_self_test);
        let args = parse_strs(&["--control", "off", "--visual-delay-ms", "120"]).unwrap();
        assert!(!args.control);
        assert_eq!(args.visual_delay_ms, 120);
        assert!(parse_strs(&["--delay-self-test"]).unwrap().delay_self_test);
        assert!(message(&["--delay-self-test", "--control", "off"]).contains("needs the control"));
        assert!(message(&["--visual-delay-ms", "501"]).contains("between 0 and 500"));
        assert!(message(&["--control", "maybe"]).contains("on or off"));
    }

    #[test]
    fn parses_the_calibration_options() {
        let defaults = parse_strs(&[]).unwrap();
        assert!(!defaults.calibrate, "no sound unless asked for");
        assert_eq!(defaults.click_amplitude, 0.08);
        let args = parse_strs(&["--calibrate", "--click-amplitude", "0.05"]).unwrap();
        assert!(args.calibrate);
        assert_eq!(args.click_amplitude, 0.05);
        assert!(message(&["--click-amplitude", "0.05"]).contains("needs --calibrate"));
        assert!(message(&["--calibrate", "--click-amplitude", "0.5"]).contains("between"));
        assert!(message(&["--calibrate", "--click-amplitude", "0"]).contains("between"));
        assert!(message(&["--calibrate", "--control", "off"]).contains("control window"));
        assert!(message(&["--calibrate", "--source", "timeline"]).contains("live source"));
        assert!(
            message(&[
                "--calibrate",
                "--ipc-test",
                "json",
                "--auto-exit-seconds",
                "90"
            ])
            .contains("--ipc-test")
        );
    }

    #[test]
    fn parses_the_gpu_diagnostic_options() {
        let args = parse_strs(&["--render", "blank", "--render-scale-percent", "50"]).unwrap();
        assert_eq!(args.render, Render::Blank);
        assert_eq!(args.render_scale_percent, 50);
        assert_eq!(parse_strs(&[]).unwrap().render_scale_percent, 100);
        assert!(message(&["--render", "wireframe"]).contains("bass, pattern or blank"));
        assert!(message(&["--render-scale-percent", "5"]).contains("between 10 and 100"));
        assert!(message(&["--render-scale-percent", "101"]).contains("between 10 and 100"));
        assert_eq!(
            parse_strs(&["--render-scale-percent", "10"])
                .unwrap()
                .render_scale_percent,
            10
        );
    }

    #[test]
    fn auto_exit_cannot_be_disabled() {
        assert!(message(&["--auto-exit-seconds", "0"]).contains("at least 1"));
        assert!(message(&["--toggle-every-seconds", "0"]).contains("at least 1"));
    }

    #[test]
    fn rejects_bad_values_with_a_message_that_names_the_option() {
        assert!(message(&["--auto-exit-seconds", "soon"]).contains("--auto-exit-seconds"));
        assert!(message(&["--auto-exit-seconds", "-3"]).contains("not a valid number"));
        assert!(message(&["--monitor", "x"]).contains("--monitor"));
        assert!(message(&["--size", "640"]).contains("--size"));
        assert!(message(&["--size", "640x"]).contains("--size"));
        assert!(message(&["--size", "0x360"]).contains("at least 1"));
        assert!(message(&["--offset", "10;20"]).contains("--offset"));
        assert!(message(&["--click-through", "maybe"]).contains("on or off"));
    }

    #[test]
    fn rejects_missing_values_and_unknown_options() {
        assert!(message(&["--monitor"]).contains("needs a value"));
        assert!(message(&["--stats-file"]).contains("needs a value"));
        assert!(message(&["--fullscreen"]).contains("unknown option"));
    }

    #[test]
    fn help_is_not_an_error_message() {
        assert_eq!(parse_strs(&["--help"]), Err(ArgsError::Help));
        assert_eq!(parse_strs(&["-h"]), Err(ArgsError::Help));
    }

    #[test]
    fn later_options_override_earlier_ones() {
        let args = parse_strs(&["--monitor", "0", "--monitor", "2"]).unwrap();
        assert_eq!(args.monitor, Some(2));
    }
}
