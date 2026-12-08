//! WAV reading and writing (`hound`, Apache-2.0). Analysis works on mono, so files with more
//! channels are averaged down, as the app does with its capture (§5).

use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

#[derive(Debug, thiserror::Error)]
pub enum WavError {
    #[error(transparent)]
    Wav(#[from] hound::Error),
    #[error("could not create {0}: {1}")]
    Directory(String, std::io::Error),
    #[error("unsupported WAV format: {0}")]
    Unsupported(String),
    #[error("the file has no audio in it")]
    Empty,
}

/// Mono audio and its sample rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub samples: Vec<f32>,
    pub sample_rate_hz: u32,
}

impl Audio {
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.sample_rate_hz)
    }
}

/// Writes mono 32-bit float samples. The output is byte for byte the same for the same input.
pub fn write_mono(path: &Path, samples: &[f32], sample_rate_hz: u32) -> Result<(), WavError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| WavError::Directory(parent.display().to_string(), e))?;
    }
    let spec = WavSpec {
        channels: 1,
        sample_rate: sample_rate_hz,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer = WavWriter::create(path, spec)?;
    for &sample in samples {
        writer.write_sample(sample)?;
    }
    writer.finalize()?;
    Ok(())
}

/// Reads a WAV file (16, 24 or 32-bit integer, or 32-bit float) and averages its channels to
/// mono.
pub fn read_mono(path: &Path) -> Result<Audio, WavError> {
    let mut reader = WavReader::open(path)?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels).max(1);
    let interleaved: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => reader.samples::<f32>().collect::<Result<_, _>>()?,
        (SampleFormat::Int, bits @ (16 | 24 | 32)) => {
            let scale = 1.0 / (1u64 << (bits - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()?
        }
        (format, bits) => {
            return Err(WavError::Unsupported(format!(
                "{bits}-bit {format:?} (use 16, 24 or 32-bit integer, or 32-bit float)"
            )));
        }
    };
    let samples: Vec<f32> = interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();
    if samples.is_empty() {
        return Err(WavError::Empty);
    }
    Ok(Audio {
        samples,
        sample_rate_hz: spec.sample_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("viz-cli-{}-{name}", std::process::id()))
    }

    #[test]
    fn float_samples_survive_a_round_trip_exactly() {
        let path = scratch("round-trip.wav");
        let samples: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.37).sin() * 0.8).collect();
        write_mono(&path, &samples, 48_000).unwrap();
        let back = read_mono(&path).unwrap();
        assert_eq!(back.sample_rate_hz, 48_000);
        assert_eq!(back.samples, samples);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_same_samples_give_the_same_bytes() {
        let (a, b) = (scratch("same-a.wav"), scratch("same-b.wav"));
        let samples: Vec<f32> = (0..500).map(|i| (i as f32 * 0.1).cos()).collect();
        write_mono(&a, &samples, 48_000).unwrap();
        write_mono(&b, &samples, 48_000).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        std::fs::remove_file(&a).unwrap();
        std::fs::remove_file(&b).unwrap();
    }

    /// Writes a WAV with the given layout through hound directly.
    fn write_raw(path: &Path, spec: WavSpec, frames: &[&[i32]]) {
        let mut writer = WavWriter::create(path, spec).unwrap();
        for frame in frames {
            for &sample in *frame {
                writer.write_sample(sample).unwrap();
            }
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn integer_files_are_scaled_and_stereo_is_averaged() {
        let path = scratch("stereo16.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        // Left full scale, right silent; then both at half scale.
        write_raw(&path, spec, &[&[i16::MAX as i32, 0], &[16_384, 16_384]]);
        let audio = read_mono(&path).unwrap();
        assert_eq!(audio.sample_rate_hz, 44_100);
        assert_eq!(audio.samples.len(), 2);
        assert!((audio.samples[0] - 0.5).abs() < 1e-3, "{:?}", audio.samples);
        assert!((audio.samples[1] - 0.5).abs() < 1e-3);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn unsupported_and_empty_files_are_reported() {
        let eight = scratch("eight.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 8_000,
            bits_per_sample: 8,
            sample_format: SampleFormat::Int,
        };
        write_raw(&eight, spec, &[&[1], &[2]]);
        assert!(matches!(read_mono(&eight), Err(WavError::Unsupported(_))));
        std::fs::remove_file(&eight).unwrap();

        let empty = scratch("empty.wav");
        write_mono(&empty, &[], 48_000).unwrap();
        assert!(matches!(read_mono(&empty), Err(WavError::Empty)));
        std::fs::remove_file(&empty).unwrap();

        assert!(read_mono(&scratch("missing.wav")).is_err());
    }
}
