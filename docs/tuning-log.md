# Tuning log

Every DSP or visual threshold change and the reason for it (guardrail G10). No magic numbers: each tunable lives in `DspConfig` or a Visual's params, with units and a default.
A change must hold on the synthetic suite plus at least 5 varied corpus tracks (G11), and the owner's listening checkpoint decides.

| Date | Parameter (unit) | Old → new | Reason | Evidence (tests, tracks, listening result) |
|---|---|---|---|---|
| 2026-12-01 | `DspConfig.fft_size` (samples) | (new) → 2048 | §6.1 starting point: 43 ms window at 48 kHz | viz-dsp unit tests; not yet listened to |
| 2026-12-01 | `DspConfig.hop_size` (samples) | (new) → 512 | §6.1 starting point: about 94 frames/s | viz-dsp unit tests |
| 2026-12-01 | `DspConfig.spectrum_min_hz` / `spectrum_max_hz` (Hz) | (new) → 25 / 16000 | Covers kick fundamentals to the top of most music; above 16 kHz there is little to draw | viz-dsp unit tests |
| 2026-12-01 | `DspConfig.display_floor_dbfs` / `display_ceiling_dbfs` (dBFS) | (new) → -70 / -10 | Fixed display range until AGC (§6.2, M2); typical music bands sit in this range | Synthetic tests only; to be judged by ear in the M1 listening checkpoint |
| 2026-12-01 | `PipelineConfig.frame_rate_hz` (frames/s) | (new) → 60 | §4.2: about 60 FeatureFrames/s to the renderer; analysis runs at about 94/s and is decimated | viz-engine pipeline tests (mean spacing 16.7 ms) |
| 2026-12-01 | `PipelineConfig.silence_gap_s` (s) | (new) → 0.05 | System-mix loopback sends no packets during silence (S2 finding 1); after 50 ms without one, silent frames keep the renderer fed. Longer than the 10 ms packet period, short enough that the visual goes dark promptly | viz-engine pipeline tests; live run |
| 2026-12-01 | `EngineConfig.poll_ms` (ms) | (new) → 4 | Analysis thread wake-up period: adds 0–4 ms to latency (G12 budget 50 ms) without busy-waiting (G18) | `engine_monitor` live run, 2026-12-01, 75 s of music: packet-arrival-to-frame latency p50 7.0 ms, p95 12.3 ms, max 13.8 ms; 59–61 frames/s; no drops |
| 2026-12-01 | `EngineConfig.ring_seconds` / `ring_packets` / `output_capacity` | (new) → 1.0 s / 512 / 8 frames | Room for the analysis thread to stall up to about a second before packets drop; 8 frames (133 ms) before frames drop if the consumer stalls | Not tuned; drop counters are reported |
| 2026-12-01 | `JitterBuffer.holdMs` / `staleMs` (ms) | (new) → 15 / 250 | Frames arrive up to about 14 ms after the fastest one (ADR 002, M1 task 4), so holding 15 ms keeps the frame for "now" always present; after 250 ms with no frame to show, the stream counts as stalled and the visual goes dark | Vitest `feature-source.test.ts`; live run with 0 lost frames |
| 2026-12-01 | Bass glow `bassFloor` / `bassCeiling` (band level 0-1) | (new) → 0.15 / 0.75 | Maps the louder of the sub and bass bands to glow. Without AGC (M2), speakers at volume 20 put music around 0.25-0.5 and earphones around 0.6-0.85 (M1 task 3 run), so the range covers both | Synthetic kick timeline only; **to be judged by ear in the M1 checkpoint** |
| 2026-12-01 | Bass glow `attackMs` / `releaseMs` (ms) | (new) → 15 / 180 | Fast enough to land on the kick (67% within one 60 fps frame), slow enough to fade between beats at 120 BPM | Vitest `bass-glow-model.test.ts` |
| 2026-12-01 | Bass glow `maxAlpha`, `height`, `restHeight`, `wave` | (new) → 0.7, 0.35, 0.35, 0.03 | Visible over a desktop without hiding it; glow fills at most the bottom third | Pixel probe: max alpha 0.64 on the synthetic timeline |
| 2026-12-01 | SafetyLimiter `maxFlashesPerSecond` / `flashDelta` | (new) → 3 / 0.1 | WCAG 2.3.1 (three flashes, 10% luminance change), see ADR 004 | Flash-stress tests in `safety-limiter.test.ts` |
| 2026-12-04 | Visual delay range / step / default (ms) | (new) → 0 to 500 / 5 / 0 | §4.4 range and default. A 5 ms step is fine enough to line the picture up with Bluetooth audio (100 to 200 ms) by eye | `--delay-self-test`: mean frame age at the overlay rose by 251.6 ms at 250 and 501.8 ms at 500 |
| 2026-12-01 | `DspConfig.silence_floor_dbfs` (dBFS) | (new) → -60 | §6.2 noise-gate starting point; silence must stay dark | Silence and -70 dBFS noise read silent in tests. Note S2 finding 4: on software-volume outputs at low volume, quiet music can fall under this. |
