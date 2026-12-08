//! Offline analysis (CLAUDE.md §11): runs mono samples through the same [`Pipeline`] the app
//! uses, fed in 10 ms packets with the arrival times a live capture would give, so the frames
//! (60 per second, onset events carried over) are the ones the renderer would receive.

use std::io::{BufWriter, Write};
use std::path::Path;

use serde::Serialize;
use viz_dsp::{ConfigError, DspConfig};
use viz_engine::{FrameOrigin, Pipeline, PipelineConfig};
use viz_features::{FeatureFrame, SCHEMA_VERSION};

/// Audio fed to the pipeline at a time, in milliseconds: what WASAPI delivers (§5, spike S2).
const PACKET_MS: u32 = 10;

/// Analyses `samples` (mono, at `sample_rate_hz`) into the frames the engine would send.
pub fn analyze(samples: &[f32], sample_rate_hz: u32) -> Result<Vec<FeatureFrame>, ConfigError> {
    let config = PipelineConfig {
        dsp: DspConfig {
            sample_rate_hz: sample_rate_hz as f32,
            ..DspConfig::default()
        },
        ..PipelineConfig::default()
    };
    let mut pipeline = Pipeline::new(config)?;
    let packet = ((sample_rate_hz / 1000) * PACKET_MS).max(1) as usize;
    let mut frames = Vec::with_capacity(samples.len() / (sample_rate_hz as usize / 60).max(1));
    let mut fed = 0usize;
    for chunk in samples.chunks(packet) {
        fed += chunk.len();
        let arrival_s = fed as f64 / f64::from(sample_rate_hz);
        pipeline.push_packet([chunk, &[]], arrival_s, &mut |frame, origin| {
            if origin == FrameOrigin::Audio {
                frames.push(frame);
            }
        });
    }
    Ok(frames)
}

/// Where the analysed audio came from, for the person reading the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// The file's name, without its folder.
    pub file: String,
    pub sample_rate_hz: u32,
    pub seconds: f64,
}

/// The JSON written by `analyze`: what the frame harness (`TimelineSource`) reads.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FeatureFile<'a> {
    schema_version: u32,
    source: &'a Source,
    frame_count: usize,
    frames: &'a [FeatureFrame],
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("could not write {0}: {1}")]
    Io(String, std::io::Error),
    #[error("could not encode the features: {0}")]
    Json(#[from] serde_json::Error),
}

/// Writes the frames and where they came from as compact JSON.
pub fn write_features(
    path: &Path,
    source: &Source,
    frames: &[FeatureFrame],
) -> Result<(), WriteError> {
    let io = |e| WriteError::Io(path.display().to_string(), e);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let mut out = BufWriter::new(std::fs::File::create(path).map_err(io)?);
    let file = FeatureFile {
        schema_version: SCHEMA_VERSION,
        source,
        frame_count: frames.len(),
        frames,
    };
    serde_json::to_writer(&mut out, &file)?;
    out.flush().map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use viz_dsp::scenes;

    #[test]
    fn frames_come_out_at_about_60_per_second_in_time_order() {
        let scene = scenes::kicks(6.0, 120.0);
        let frames = analyze(&scene.signal, 48_000).unwrap();
        // The first needs a full 2048-sample window (43 ms).
        let expected = ((6.0 - 2048.0 / 48_000.0) * 60.0) as usize;
        assert!(
            frames.len().abs_diff(expected) <= 2,
            "{} frames",
            frames.len()
        );
        assert!(
            frames
                .windows(2)
                .all(|w| w[1].t > w[0].t && w[1].seq == w[0].seq + 1)
        );
        assert!(frames.iter().all(|f| f.schema_version == SCHEMA_VERSION));
    }

    #[test]
    fn a_kick_pattern_gives_kick_events_in_the_frames() {
        let scene = scenes::kicks(8.0, 120.0);
        let frames = analyze(&scene.signal, 48_000).unwrap();
        let kicks = frames.iter().filter(|f| f.onset.kick).count();
        // 16 kicks; the first is lost to the very start of the signal at worst.
        assert!((15..=16).contains(&kicks), "{kicks} kick events");
        assert!(frames.iter().all(|f| !f.onset.snare && !f.onset.hat));
    }

    #[test]
    fn other_sample_rates_work_and_unusable_ones_are_refused() {
        let silence = vec![0.0; 44_100 * 2];
        assert!(analyze(&silence, 44_100).is_ok());
        // The top band reaches 20 kHz, which a 32 kHz signal cannot hold.
        assert!(analyze(&vec![0.0; 32_000], 32_000).is_err());
    }

    #[test]
    fn the_file_holds_the_frames_and_names_the_source() {
        let scene = scenes::silence(1.0);
        let frames = analyze(&scene.signal, 48_000).unwrap();
        let path =
            std::env::temp_dir().join(format!("viz-cli-{}-features.json", std::process::id()));
        let source = Source {
            file: "silence.wav".to_owned(),
            sample_rate_hz: 48_000,
            seconds: 1.0,
        };
        write_features(&path, &source, &frames).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(json["schemaVersion"], SCHEMA_VERSION);
        assert_eq!(json["source"]["file"], "silence.wav");
        assert_eq!(json["frameCount"], frames.len());
        assert_eq!(json["frames"].as_array().map(Vec::len), Some(frames.len()));
        assert_eq!(json["frames"][0]["level"]["silent"], true);
        std::fs::remove_file(&path).unwrap();
    }
}
