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
