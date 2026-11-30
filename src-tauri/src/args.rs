//! Command-line options for the S1 overlay spike (CLAUDE.md section 12, M0).
//!
//! Every run that opens a transparent, topmost window must exit on its own (G17), so
//! `--auto-exit-seconds` has a default and cannot be switched off.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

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
  --help                       Show this help

GPU diagnostics (spike S1):
  --render <pattern|blank>     Draw the test pattern (default) or clear to transparent only
  --render-scale-percent <n>   Canvas buffer size as a percentage of device pixels,
                               10 to 100 (default 100); the browser scales it up

While running: Ctrl+Alt+Shift+O toggles click-through, Ctrl+Alt+Shift+Q quits.";

/// What the page draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Render {
    /// The S1 test pattern.
    Pattern,
    /// Clear to transparent every frame and draw nothing (GPU diagnostic).
    Blank,
}

impl Render {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pattern => "pattern",
            Self::Blank => "blank",
        }
    }
}

/// Smallest and largest allowed `--render-scale-percent`.
pub const RENDER_SCALE_PERCENT_RANGE: std::ops::RangeInclusive<u32> = 10..=100;

/// Parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Canvas buffer size as a percentage of device pixels.
    pub render_scale_percent: u32,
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
            render: Render::Pattern,
            render_scale_percent: 100,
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

/// Parses the arguments after the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Args, ArgsError> {
    let mut out = Args::default();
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
                    "pattern" => Render::Pattern,
                    "blank" => Render::Blank,
                    other => {
                        return Err(invalid(format!(
                            "{flag}: expected pattern or blank, got {other:?}"
                        )));
                    }
                };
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
            other => return Err(invalid(format!("unknown option {other:?}"))),
        }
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
    fn parses_the_gpu_diagnostic_options() {
        let args = parse_strs(&["--render", "blank", "--render-scale-percent", "50"]).unwrap();
        assert_eq!(args.render, Render::Blank);
        assert_eq!(args.render_scale_percent, 50);
        assert_eq!(parse_strs(&[]).unwrap().render, Render::Pattern);
        assert_eq!(parse_strs(&[]).unwrap().render_scale_percent, 100);
        assert!(message(&["--render", "wireframe"]).contains("pattern or blank"));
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
