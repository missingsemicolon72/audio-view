//! Spike S3 (CLAUDE.md §12, M0): stream synthetic frames from Rust to the page over a Tauri
//! `Channel` at a fixed rate, so the page can time their arrival (jitter, loss, latency).
//!
//! Frames carry a sequence number and the send time on this process's monotonic clock. The
//! page compares arrival spacing with send spacing, which needs no shared clock.

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::args::{IpcMode, IpcTest};

/// Bytes before the f32 values in a raw frame: u32 seq, u32 zero, f64 send time in ms.
pub const RAW_HEADER_BYTES: usize = 16;
const F32_BYTES: usize = 4;

/// Deterministic stand-in values in [0, 1), so every run sends the same bytes (no randomness
/// source, in the spirit of G13). Numerical Recipes LCG constants.
struct Filler(u32);

impl Filler {
    const MULTIPLIER: u32 = 1_664_525;
    const INCREMENT: u32 = 1_013_904_223;
    /// The top 24 bits become the mantissa of a value in [0, 1).
    const MANTISSA_BITS: u32 = 24;

    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::INCREMENT);
        (self.0 >> (32 - Self::MANTISSA_BITS)) as f32 / (1u32 << Self::MANTISSA_BITS) as f32
    }
}

/// Writes one raw frame into `out`, replacing its contents.
pub fn encode_raw(seq: u32, send_ms: f64, values: &[f32], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&send_ms.to_le_bytes());
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

/// One JSON frame: `{"seq": .., "tSendMs": .., "data": [..]}`.
pub fn encode_json(seq: u32, send_ms: f64, values: &[f32]) -> String {
    json!({ "seq": seq, "tSendMs": send_ms, "data": values }).to_string()
}

/// Starts the sender on its own thread and calls `report` with a summary when it is done.
/// `clock` is the zero point of the send timestamps.
pub fn spawn<F>(
    on_frame: Channel<InvokeResponseBody>,
    test: IpcTest,
    clock: Instant,
    report: F,
) -> std::io::Result<()>
where
    F: FnOnce(Value) + Send + 'static,
{
    thread::Builder::new()
        .name("ipc-test".to_owned())
        .spawn(move || report(run(&on_frame, test, clock)))
        .map(|_| ())
}

fn run(on_frame: &Channel<InvokeResponseBody>, test: IpcTest, clock: Instant) -> Value {
    let period = Duration::from_secs_f64(1.0 / f64::from(test.hz));
    let planned = test.hz * test.seconds;
    let mut values = vec![0f32; test.floats as usize];
    let mut filler = Filler(1);
    let mut raw = Vec::with_capacity(RAW_HEADER_BYTES + values.len() * F32_BYTES);
    let mut sent = 0u32;
    let mut bytes_total = 0u64;
    let mut lateness_sum_ms = 0.0f64;
    let mut lateness_max_ms = 0.0f64;
    let mut error = None;

    let begin = Instant::now();
    for seq in 0..planned {
        // Fixed schedule, so one late frame does not push all the later ones back.
        let due = begin + period * seq;
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        let late_ms = Instant::now().saturating_duration_since(due).as_secs_f64() * 1000.0;
        lateness_sum_ms += late_ms;
        lateness_max_ms = lateness_max_ms.max(late_ms);

        for value in &mut values {
            *value = filler.next();
        }
        let send_ms = clock.elapsed().as_secs_f64() * 1000.0;
        let body = match test.mode {
            IpcMode::Json => {
                let text = encode_json(seq, send_ms, &values);
                bytes_total += text.len() as u64;
                InvokeResponseBody::Json(text)
            }
            IpcMode::Raw => {
                encode_raw(seq, send_ms, &values, &mut raw);
                bytes_total += raw.len() as u64;
                InvokeResponseBody::Raw(raw.clone())
            }
        };
        if let Err(e) = on_frame.send(body) {
            error = Some(e.to_string());
            break;
        }
        sent += 1;
    }

    let per_frame = |total: f64| {
        if sent == 0 {
            0.0
        } else {
            total / f64::from(sent)
        }
    };
    json!({
        "mode": test.mode.as_str(),
        "hz": test.hz,
        "seconds": test.seconds,
        "floats": test.floats,
        "frames_planned": planned,
        "frames_sent": sent,
        "bytes_per_frame_mean": per_frame(bytes_total as f64),
        "send_lateness_ms": { "mean": per_frame(lateness_sum_ms), "max": lateness_max_ms },
        "error": error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_frames_have_the_documented_layout() {
        let mut out = Vec::new();
        encode_raw(7, 1234.5, &[0.25, -1.0], &mut out);
        assert_eq!(out.len(), RAW_HEADER_BYTES + 2 * F32_BYTES);
        assert_eq!(out[0..4], 7u32.to_le_bytes());
        assert_eq!(out[4..8], [0; 4]);
        assert_eq!(out[8..16], 1234.5f64.to_le_bytes());
        assert_eq!(out[16..20], 0.25f32.to_le_bytes());
        assert_eq!(out[20..24], (-1.0f32).to_le_bytes());
        encode_raw(8, 0.0, &[], &mut out);
        assert_eq!(
            out.len(),
            RAW_HEADER_BYTES,
            "the buffer is replaced, not appended to"
        );
    }

    #[test]
    fn json_frames_round_trip() {
        let text = encode_json(3, 16.5, &[0.5, 0.25]);
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["seq"], 3);
        assert_eq!(value["tSendMs"], 16.5);
        assert_eq!(value["data"], json!([0.5, 0.25]));
    }

    #[test]
    fn filler_is_deterministic_and_in_range() {
        let first: Vec<f32> = (0..1000).scan(Filler(1), |f, _| Some(f.next())).collect();
        let again: Vec<f32> = (0..1000).scan(Filler(1), |f, _| Some(f.next())).collect();
        assert_eq!(first, again);
        assert!(first.iter().all(|v| (0.0..1.0).contains(v)));
        assert!(first.windows(2).any(|w| w[0] != w[1]));
    }
}
