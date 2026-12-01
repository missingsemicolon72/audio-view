# Tuning log

Every DSP or visual threshold change and the reason for it (guardrail G10). No magic numbers: each tunable lives in `DspConfig` or a Visual's params, with units and a default.
A change must hold on the synthetic suite plus at least 5 varied corpus tracks (G11), and the owner's listening checkpoint decides.

| Date | Parameter (unit) | Old → new | Reason | Evidence (tests, tracks, listening result) |
|---|---|---|---|---|
| 2026-12-01 | `DspConfig.fft_size` (samples) | (new) → 2048 | §6.1 starting point: 43 ms window at 48 kHz | viz-dsp unit tests; not yet listened to |
| 2026-12-01 | `DspConfig.hop_size` (samples) | (new) → 512 | §6.1 starting point: about 94 frames/s | viz-dsp unit tests |
| 2026-12-01 | `DspConfig.spectrum_min_hz` / `spectrum_max_hz` (Hz) | (new) → 25 / 16000 | Covers kick fundamentals to the top of most music; above 16 kHz there is little to draw | viz-dsp unit tests |
| 2026-12-01 | `DspConfig.display_floor_dbfs` / `display_ceiling_dbfs` (dBFS) | (new) → -70 / -10 | Fixed display range until AGC (§6.2, M2); typical music bands sit in this range | Synthetic tests only; to be judged by ear in the M1 listening checkpoint |
| 2026-12-01 | `DspConfig.silence_floor_dbfs` (dBFS) | (new) → -60 | §6.2 noise-gate starting point; silence must stay dark | Silence and -70 dBFS noise read silent in tests. Note S2 finding 4: on software-volume outputs at low volume, quiet music can fall under this. |
