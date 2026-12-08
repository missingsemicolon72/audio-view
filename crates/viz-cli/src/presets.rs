//! The synthetic signals `viz-cli synth` can make (CLAUDE.md §11.1). Each is built from the
//! generators and scenes of `viz-dsp`, so the CLI, the tests and the golden files all describe
//! the same audio.

use clap::ValueEnum;
use viz_dsp::scenes::{self, Scene};

/// A signal `synth` can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Preset {
    /// Digital silence.
    Silence,
    /// A steady sine (`--hz`, `--amplitude`).
    Sine,
    /// A 100 ms burst of white noise at the start of every second.
    NoiseBursts,
    /// A click on every beat (`--bpm`).
    ClickTrack,
    /// A kick on every beat (`--bpm`).
    Kicks,
    /// A snare on every beat (`--bpm`).
    Snares,
    /// A hat on every eighth note (`--bpm`).
    Hats,
    /// Kick on beats 1 and 3, snare on 2 and 4, hat on every eighth (`--bpm`).
    FullBeat,
    /// A steady bass note and noise bed under a kick on every beat (`--bpm`).
    DenseBass,
}

/// Every preset, for tests and the golden files.
pub const ALL: [Preset; 9] = [
    Preset::Silence,
    Preset::Sine,
    Preset::NoiseBursts,
    Preset::ClickTrack,
    Preset::Kicks,
    Preset::Snares,
    Preset::Hats,
    Preset::FullBeat,
    Preset::DenseBass,
];

/// Settings of a preset; each preset uses the ones that mean something to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// Length in seconds.
    pub seconds: f32,
    /// Tempo in beats per minute.
    pub bpm: f32,
    /// Pitch of the sine, in Hz.
    pub hz: f32,
    /// Peak amplitude of the sine, linear.
    pub amplitude: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            seconds: 12.0,
            bpm: 120.0,
            hz: 1_000.0,
            amplitude: 0.1,
        }
    }
}

impl Options {
    /// Checks every setting; the message names the one that is wrong.
    pub fn validate(&self) -> Result<(), String> {
        let check = |name: &str, value: f32, low: f32, high: f32| {
            if value.is_finite() && (low..=high).contains(&value) {
                Ok(())
            } else {
                Err(format!(
                    "--{name} must be between {low} and {high}, got {value}"
                ))
            }
        };
        check("seconds", self.seconds, 1.0, 600.0)?;
        check("bpm", self.bpm, 40.0, 240.0)?;
        check("hz", self.hz, 20.0, 20_000.0)?;
        check("amplitude", self.amplitude, 0.001, 1.0)
    }
}

impl Preset {
    /// Builds the signal and its true hit times. Call [`Options::validate`] first.
    pub fn build(self, o: &Options) -> Scene {
        match self {
            Self::Silence => scenes::silence(o.seconds),
            Self::Sine => scenes::sine(o.hz, o.amplitude, o.seconds),
            Self::NoiseBursts => scenes::noise_bursts(o.seconds),
            Self::ClickTrack => scenes::click_track(o.seconds, o.bpm),
            Self::Kicks => scenes::kicks(o.seconds, o.bpm),
            Self::Snares => scenes::snares(o.seconds, o.bpm),
            Self::Hats => scenes::hats(o.seconds, o.bpm),
            Self::FullBeat => scenes::full_beat(o.seconds, o.bpm),
            Self::DenseBass => scenes::dense_bass(o.seconds, o.bpm),
        }
    }

    /// The name used on the command line and for the golden file.
    pub fn name(self) -> String {
        self.to_possible_value()
            .map(|v| v.get_name().to_owned())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_builds_a_signal_of_the_requested_length() {
        let options = Options {
            seconds: 3.0,
            ..Options::default()
        };
        for preset in ALL {
            let scene = preset.build(&options);
            assert_eq!(scene.signal.len(), 3 * 48_000, "{}", preset.name());
        }
    }

    #[test]
    fn names_are_the_kebab_case_command_line_words() {
        assert_eq!(Preset::FullBeat.name(), "full-beat");
        assert_eq!(Preset::NoiseBursts.name(), "noise-bursts");
        assert_eq!(Preset::Silence.name(), "silence");
        let mut names: Vec<String> = ALL.iter().map(|p| p.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), ALL.len(), "names must be unique");
    }

    #[test]
    fn options_are_checked() {
        assert!(Options::default().validate().is_ok());
        let bad = |change: fn(&mut Options)| {
            let mut o = Options::default();
            change(&mut o);
            o.validate().unwrap_err()
        };
        assert!(bad(|o| o.seconds = 0.0).contains("--seconds"));
        assert!(bad(|o| o.bpm = 500.0).contains("--bpm"));
        assert!(bad(|o| o.hz = 5.0).contains("--hz"));
        assert!(bad(|o| o.amplitude = 2.0).contains("--amplitude"));
        assert!(bad(|o| o.seconds = f32::NAN).contains("--seconds"));
    }

    #[test]
    fn presets_with_hits_report_them() {
        let options = Options {
            seconds: 4.0,
            ..Options::default()
        };
        assert!(Preset::Silence.build(&options).hits.is_empty());
        assert!(Preset::Sine.build(&options).hits.is_empty());
        assert_eq!(Preset::Kicks.build(&options).hits.len(), 8);
        assert_eq!(Preset::ClickTrack.build(&options).hits.len(), 8);
    }
}
