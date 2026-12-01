//! Level conversions shared by the analysis code.

/// Level reported for digital silence, in dBFS.
pub const SILENCE_DBFS: f32 = -120.0;

/// Converts a linear amplitude (1.0 = full scale) to dBFS, never below [`SILENCE_DBFS`].
pub fn to_dbfs(amplitude: f32) -> f32 {
    if amplitude <= 0.0 {
        return SILENCE_DBFS;
    }
    (20.0 * amplitude.log10()).max(SILENCE_DBFS)
}

/// Maps a level in dBFS linearly onto 0 to 1 between `floor` and `ceiling`, clamped.
pub fn normalize_db(dbfs: f32, floor: f32, ceiling: f32) -> f32 {
    ((dbfs - floor) / (ceiling - floor)).clamp(0.0, 1.0)
}

/// Averages interleaved channels into mono (§5: analysis runs on a mono downmix). Writes
/// `min(input frames, out.len())` frames and returns that count. Allocation-free.
pub fn downmix(interleaved: &[f32], channels: usize, out: &mut [f32]) -> usize {
    if channels == 0 {
        return 0;
    }
    let scale = 1.0 / channels as f32;
    let mut frames = 0;
    for (target, frame) in out.iter_mut().zip(interleaved.chunks_exact(channels)) {
        *target = frame.iter().sum::<f32>() * scale;
        frames += 1;
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_dbfs() {
        assert!(to_dbfs(1.0).abs() < 1e-6);
        assert!((to_dbfs(0.5) + 6.0206).abs() < 1e-3);
        assert_eq!(to_dbfs(0.0), SILENCE_DBFS);
        assert_eq!(to_dbfs(-1.0), SILENCE_DBFS);
        assert_eq!(to_dbfs(1e-9), SILENCE_DBFS);
    }

    #[test]
    fn normalizes_and_clamps() {
        assert_eq!(normalize_db(-70.0, -70.0, -10.0), 0.0);
        assert_eq!(normalize_db(-10.0, -70.0, -10.0), 1.0);
        assert!((normalize_db(-40.0, -70.0, -10.0) - 0.5).abs() < 1e-6);
        assert_eq!(normalize_db(-120.0, -70.0, -10.0), 0.0);
        assert_eq!(normalize_db(3.0, -70.0, -10.0), 1.0);
    }

    #[test]
    fn downmixes_stereo() {
        let mut out = [0.0; 4];
        let frames = downmix(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2, &mut out);
        assert_eq!(frames, 3);
        assert_eq!(out[..3], [0.5, 0.5, 0.0]);
        assert_eq!(out[3], 0.0, "only the frames present are written");
    }

    #[test]
    fn downmix_stops_at_the_output_length_and_handles_zero_channels() {
        let mut out = [0.0; 1];
        assert_eq!(downmix(&[0.2, 0.4, 0.6, 0.8], 2, &mut out), 1);
        assert!((out[0] - 0.3).abs() < 1e-6);
        assert_eq!(downmix(&[1.0], 0, &mut out), 0);
    }
}
