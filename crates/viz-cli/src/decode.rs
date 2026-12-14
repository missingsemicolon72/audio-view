//! Reading audio files of any common format for `viz-cli analyze` (CLAUDE.md §3: `hound` for
//! WAV, `symphonia` for mp3, AAC in m4a, flac, ogg and the rest; FFmpeg is not linked).
//!
//! Offline tooling only. `symphonia` is MPL-2.0 and used unmodified (§9). A file is decoded in
//! memory to mono samples at its own sample rate; nothing is written, and the audio never
//! leaves this process (G1, G5).

use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, TrackType, probe::Hint};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::wav::{self, Audio, WavError};

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error(transparent)]
    Wav(#[from] WavError),
    #[error("could not open {0}: {1}")]
    Open(String, std::io::Error),
    #[error(
        "this is not an audio format that can be read (mp3, m4a/aac, flac, ogg and wav are): {0}"
    )]
    Format(String),
    #[error("the file has no audio track")]
    NoAudioTrack,
    #[error("decoding stopped: {0}")]
    Decode(String),
    #[error("the sample rate or channel count changed in the middle of the file")]
    FormatChanged,
    #[error("the file has no audio in it")]
    Empty,
}

/// A decoded file: mono audio, and how many packets could not be decoded and were skipped (a
/// few are normal at the start of some mp3 files; many mean a damaged file).
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub audio: Audio,
    pub skipped_packets: usize,
}

/// Reads any supported audio file as mono. WAV files go through `hound`, everything else
/// through `symphonia`.
pub fn read_mono(path: &Path) -> Result<Decoded, DecodeError> {
    let is_wav = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if is_wav {
        return Ok(Decoded {
            audio: wav::read_mono(path)?,
            skipped_packets: 0,
        });
    }
    read_mono_symphonia(path)
}

/// The `symphonia` path, also used on WAV files in the tests to check it against `hound`.
pub fn read_mono_symphonia(path: &Path) -> Result<Decoded, DecodeError> {
    let file = File::open(path).map_err(|e| DecodeError::Open(path.display().to_string(), e))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| DecodeError::Format(e.to_string()))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or(DecodeError::NoAudioTrack)?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or(DecodeError::NoAudioTrack)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| DecodeError::Format(e.to_string()))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut scratch: Vec<f32> = Vec::new();
    let mut layout: Option<(u32, usize)> = None;
    let mut skipped_packets = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            // Some files end without a clean end marker.
            Err(SymphoniaError::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(DecodeError::Decode(e.to_string())),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(buffer) => buffer,
            Err(SymphoniaError::DecodeError(_)) => {
                skipped_packets += 1;
                continue;
            }
            Err(e) => return Err(DecodeError::Decode(e.to_string())),
        };
        let spec = decoded.spec();
        let this = (spec.rate(), spec.channels().count().max(1));
        match layout {
            None => layout = Some(this),
            Some(first) if first != this => return Err(DecodeError::FormatChanged),
            Some(_) => {}
        }
        // Interleaved f32, then the channels of each frame averaged, as for WAV files.
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);
        let channels = this.1;
        samples.extend(
            scratch
                .chunks_exact(channels)
                .map(|frame| frame.iter().sum::<f32>() / channels as f32),
        );
    }

    match layout {
        Some((sample_rate_hz, _)) if !samples.is_empty() => Ok(Decoded {
            audio: Audio {
                samples,
                sample_rate_hz,
            },
            skipped_packets,
        }),
        _ => Err(DecodeError::Empty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("viz-cli-decode-{}-{name}", std::process::id()))
    }

    /// A short stereo 16-bit file with a different tone in each ear and a 22.05 kHz rate, so
    /// that the rate, the channel count and the mixing all have to come out right.
    fn write_stereo_16(path: &Path) -> Vec<f32> {
        let spec = WavSpec {
            channels: 2,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        let mut mono = Vec::new();
        for i in 0..4_000 {
            let left = ((i as f32 * 0.05).sin() * 20_000.0) as i16;
            let right = ((i as f32 * 0.11).sin() * 9_000.0) as i16;
            writer.write_sample(left).unwrap();
            writer.write_sample(right).unwrap();
            mono.push((f32::from(left) + f32::from(right)) / 2.0 / 32_768.0);
        }
        writer.finalize().unwrap();
        mono
    }

    #[test]
    fn symphonia_reads_what_hound_reads() {
        let path = scratch("stereo.wav");
        let expected = write_stereo_16(&path);
        let via_hound = wav::read_mono(&path).unwrap();
        let via_symphonia = read_mono_symphonia(&path).unwrap();
        assert_eq!(via_symphonia.skipped_packets, 0);
        assert_eq!(via_symphonia.audio.sample_rate_hz, 22_050);
        assert_eq!(via_symphonia.audio.samples.len(), expected.len());
        for ((a, b), e) in via_symphonia
            .audio
            .samples
            .iter()
            .zip(&via_hound.samples)
            .zip(&expected)
        {
            assert!((a - b).abs() < 1e-4, "symphonia {a} against hound {b}");
            assert!((a - e).abs() < 1e-4, "symphonia {a} against expected {e}");
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn read_mono_chooses_by_extension_and_gives_the_same_samples() {
        let path = scratch("choose.wav");
        write_stereo_16(&path);
        let chosen = read_mono(&path).unwrap();
        assert_eq!(chosen.audio, wav::read_mono(&path).unwrap());
        // The same bytes under another name go through symphonia, which probes the content.
        let renamed = scratch("choose.bin");
        std::fs::copy(&path, &renamed).unwrap();
        let probed = read_mono(&renamed).unwrap();
        assert_eq!(probed.audio.samples.len(), chosen.audio.samples.len());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&renamed).unwrap();
    }

    #[test]
    fn files_that_are_not_audio_or_do_not_exist_are_reported() {
        let text = scratch("notes.mp3");
        std::fs::write(&text, "this is not audio, whatever the name says").unwrap();
        assert!(matches!(read_mono(&text), Err(DecodeError::Format(_))));
        std::fs::remove_file(&text).unwrap();
        assert!(matches!(
            read_mono(&scratch("missing.flac")),
            Err(DecodeError::Open(..))
        ));
    }

    #[test]
    fn an_empty_wav_is_reported_as_empty() {
        let path = scratch("empty.wav");
        wav::write_mono(&path, &[], 48_000).unwrap();
        assert!(matches!(
            read_mono(&path),
            Err(DecodeError::Wav(WavError::Empty))
        ));
        assert!(read_mono_symphonia(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
