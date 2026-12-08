# 002. Send FeatureFrames as JSON over a Tauri Channel, kept under 8 KB

- Status: accepted
- Date: 2026-11-30

## Context

Spike S3 (`docs/spikes/S3-ipc.md`) streamed frames of about one FeatureFrame (370 values) at 60 Hz over a Tauri v2 `Channel`. Tauri 2.12.7 hands JSON messages under 8 KB, and raw messages under 1 KB, straight to the page. Larger messages need a second round trip. Measured jitter p95 was:

- JSON, about 7.2 KB, direct: 1.09 ms;
- raw, 1.5 KB, fetched: 2.63 ms, with a 29 ms outlier;
- raw, 0.8 KB, direct: 0.95 ms.

A full FeatureFrame as raw bytes is about 1.5 KB, so raw would take the slower path. JSON also works directly with the `ts-rs` generated TypeScript types (§4.3, §14).

## Decision

Send FeatureFrames as JSON over a `Channel`, serialized from typed Rust structs with `f32` fields, not through `serde_json::Value`. Keep every frame under 8 KB, with a test that checks the serialized size of a full frame.

## Consequences

- The page gets plain objects matching the generated types; no hand-written byte decoding.
- Frame size is a tested budget. If a later field (for example a larger waveform) pushes a frame over 8 KB, the options are: reduce precision, send the waveform less often, or move to a binary format with its own ADR.
- Raw transport stays available behind the same `FeatureSource` interface if measurements ever favour it.

## Schema v2 (M2 task 3, 2026-12-09)

Version 2 adds the AGC gain, the six band onset strengths and the `onset` events. The worst-case frame (every number at its longest in JSON) is **1489 bytes**, about a fifth of the 8 KB limit, so JSON over the direct path still has plenty of room for the beat, tonal and structure fields of M4 and M6. The test `a_frame_fits_the_direct_ipc_path` keeps checking it.

## Measured with real frames (M1 task 4, 2026-12-01)

`audioview.exe --auto-exit-seconds 30 --size 560x200 --stats-file out/...`, system mix, release build, laptop on mains. The page computed the statistics over its last 600 frames (10 s), using each frame's capture time `t` in place of S3's send time, so the numbers are end-to-end (engine plus channel):

- 1794 frames forwarded by the shell, 0 lost, 0 out of order, 0 malformed. Arrival interval mean 16.66 ms (60 Hz). The page rendered at 60 fps.
- Delivery jitter (|arrival spacing − capture spacing|): p50 2.1 ms, p95 9.2 ms, max 12.8 ms. Delay above the fastest frame: p50 7.3 ms, p95 12.2 ms, max 13.9 ms.
- The engine's own capture-to-emit latency in the same run: p50 7.1 ms, p95 12.0 ms, max 13.9 ms. So almost all of the spread comes from audio arriving in 10 ms WASAPI packets, not from the channel. The channel's share cannot be isolated without a send timestamp in the frame. Judging by the matching percentiles, it is within S3's 1–2.6 ms p95.
- Consequence for the renderer: its jitter buffer must hold frames back by at least about 14 ms beyond the fastest delivery, or it will run dry.
