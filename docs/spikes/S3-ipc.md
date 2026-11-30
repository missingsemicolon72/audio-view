# S3. IPC: Rust to webview at 60 Hz

- Date: 2026-11-30
- Machine: as in S1 (Windows 11 build 26300, Intel integrated GPU). **On battery** during these runs (79 %, power line offline); see finding 3.
- Build: release, Tauri 2.12.7, `@tauri-apps/api` 2.12.5.
- Time box: M0 spike.

## Question

Can the Tauri v2 `Channel` stream feature frames from Rust to the renderer at about 60 Hz with frame jitter under 5 ms p95 (§8.1)? Should the payload be JSON or raw bytes?

## Method

- `src-tauri/src/ipc_test.rs`: on `start_ipc_test`, a Rust thread sends frames on a fixed 60 Hz schedule over a `Channel<InvokeResponseBody>`. Each frame is a sequence number, the send time on the shell's monotonic clock, and N deterministic f32 values. JSON frames are `{seq, tSendMs, data}`; raw frames are 16 header bytes plus 4 bytes per value.
- `ui/src/renderer/ipc-test.ts` timestamps every arrival with `performance.now()` into preallocated arrays. `ipc-stats.ts` (unit-tested) computes:
  - jitter: |arrival spacing - send spacing| for consecutive frames, which needs no shared clock;
  - latency above the fastest frame;
  - loss, reordering and duplicates.
- The overlay keeps rendering the S1 test pattern throughout, so the test runs under normal rendering load.
- Tauri delivers JSON messages under 8 KB, and raw messages under 1 KB, straight into the page (`MAX_JSON_DIRECT_EXECUTE_THRESHOLD`, `MAX_RAW_DIRECT_EXECUTE_THRESHOLD` in tauri 2.12.7 `ipc/channel.rs`). Larger messages make the page fetch them in a second round trip. The runs cover both paths.
- Command per run: `audioview.exe [--size 720x405 --offset 80,120] --ipc-test <json|raw> [--ipc-floats N] --ipc-seconds 60 --auto-exit-seconds 70 --click-through on --stats-file out/s3-<run>.json`.

## Measurements

60 s at 60 Hz = 3,600 frames per run, 370 values per frame (about one §4.3 FeatureFrame) unless noted.

| Run | Bytes per frame | Delivery path | Received | Jitter p50 / p95 / p99 / max (ms) | Latency above best p50 / p95 / p99 (ms) |
|---|---|---|---|---|---|
| JSON, small window | 7,172 | direct | 3600 / 3600 | 0.25 / **1.09** / 1.85 / 3.1 | 0.79 / 1.58 / 2.28 |
| Raw, small window | 1,496 | fetch (second round trip) | 3600 / 3600 | 0.74 / **2.63** / 3.94 / 29.0 | 2.79 / 4.99 / 6.07 |
| Raw, 200 values, small window | 816 | direct | 3600 / 3600 | 0.25 / **0.95** / 1.78 / 6.5 | 0.78 / 1.49 / 2.13 |
| JSON, full screen (GPU at about 40 %, S1) | 7,173 | direct | 3600 / 3600 | 0.38 / **1.29** / 2.00 / 13.5 | 0.96 / 1.98 / 2.60 |

No run lost, reordered or duplicated a frame, and none produced a malformed message. The sender itself ran on average 0.5 to 0.6 ms behind schedule, with a worst case of 4 to 20 ms (Windows thread sleep).

**Control run without IPC** (same small window, 25 s): 41.7 fps, frame interval p50 24.8 ms, the same as during the IPC runs (39 to 41 fps, p50 about 24.8 ms).

**Rerun on mains power** (owner plugged in, power line online; same small window):

| Run | Render | IPC received | Jitter p50 / p95 / p99 / max (ms) | Latency above best p95 (ms) |
|---|---|---|---|---|
| Control, no IPC (20 s) | 60.00 fps, 0 missed, interval p99 17.1 ms | n/a | n/a | n/a |
| JSON, 7,173 bytes, 60 s | **60.00 fps, 0 missed**, interval p99 17.5 ms | 3600 / 3600 | 0.51 / **1.91** / 2.82 / 9.0 | 3.36 |

## Result

**S3 passes.** Every configuration delivers every frame, with jitter p95 between 0.95 and 2.6 ms, inside the 5 ms target, including under full-screen GPU load. JSON on the direct path is as good as small raw frames and clearly better than raw frames large enough to need a fetch.

## Findings

1. **Stay on the direct delivery path.** The second round trip for raw frames of 1 KB or more more than doubled p95 jitter (1.09 to 2.63 ms), added about 2 ms of typical latency, and produced the only 29 ms outlier. A full FeatureFrame as raw bytes is about 1.5 KB, so raw buys nothing.
2. **JSON frames are close to the 8 KB limit.** The test's frames were about 7.2 KB because `serde_json::json!` turns each f32 into f64 text (about 19 characters per value). Serializing typed `f32` fields directly produces shorter text, and a FeatureFrame must stay under 8 KB to keep the direct path. Decision in `docs/decisions/002-featureframe-ipc-as-json.md`.
3. **On battery the renderer ran at a steady 40 fps (25 ms per frame), with or without IPC; on mains power it ran at 60 fps in both cases.** Windows reported the display at 60 Hz throughout, so the throttling comes from power-saving behaviour (Windows, the Intel display driver, or WebView2/Chromium battery saving; which one is unverified). Visuals must therefore animate by elapsed time (`dt`), as §7.1 already requires, never by frame count. M5's frame-pacing and budget measurements must record the power state.
4. **A 60 Hz channel stream costs no render frames.** On mains power the JSON run held 60.00 fps with 0 missed frames, the same as the control. Jitter rose slightly compared with the battery run (p95 1.91 against 1.09 ms), probably because the page renders 50 % more frames, but it stays well inside the 5 ms target.
