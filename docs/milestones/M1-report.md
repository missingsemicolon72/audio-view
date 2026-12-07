# M1 milestone report: thin vertical slice

- Date: 2026-12-07
- Status: **complete, waiting for the owner's go for M2.**
- Accept criteria (CLAUDE.md §12): playing music visibly drives the shader, silence is dark, the slider shifts sync. All three are met, with the limitation under open issue 1.

## What was built

| Area | Deliverable |
|---|---|
| Features | `viz-features`: `FeatureFrame` v1 (level, 6 bands, 64-bin spectrum, silent flag), TypeScript types generated with `ts-rs`, tested to stay under 8 KB (ADR 002) |
| Analysis | `viz-dsp`: Hann STFT (2048 / 512 at 48 kHz), 6 band levels, 64 log-spaced bins, all tunables in `DspConfig`; deterministic, no allocation per frame |
| Engine | `viz-engine`: capture thread, lock-free `rtrb` packet ring, analysis thread, frames at 60 per second, silent frames when WASAPI delivers nothing, follows default-device changes, recovers from invalidated devices (ADR 003) |
| IPC | `src-tauri`: the page asks for the stream; frames go over a Tauri `Channel` as JSON (ADR 002) |
| Renderer | `FeatureSource` (live `JitterBuffer`, `TimelineSource`), frame-rate independent envelopes, the bass glow visual (premultiplied alpha, exactly transparent in silence), minimal `SafetyLimiter` (ADR 004), pixel probe, snapshots of the overlay's own canvases |
| Debug HUD | One canvas: text lines, level meter with SILENT badge, 6 band bars, 64-bin spectrum, delay readout. Hotkey Ctrl+Alt+Shift+H (global) |
| Control window | React page with the visual-delay slider, 0 to 500 ms in 5 ms steps. The shell owns the value, the overlay applies it live (ADR 005). Closing the window quits the app |
| Calibration | `--calibrate` plays a low thump once a second through the default output while the overlay glows on it, so the delay can be set by ear and eye. Control window shows a hint |
| Rules and docs | CLAUDE.md §10 commands; `docs/tuning-log.md`, `docs/dependencies.md`, `docs/listening-tests.md`, `docs/ideas.md`; ADRs 003 to 005 |

## Evidence

- **Tests:** 168 passing: 73 Rust (26 app, 17 + 2 capture, 15 dsp, 7 engine, 6 features), 62 Vitest, 33 Node script tests. fmt, clippy `-D warnings`, `cargo deny`, lint, typecheck, format, G6 guard and the release build pass.
- **Real-time rules (G9):** the capture-to-analysis packet path is tested to allocate nothing, with a counting allocator.
- **Analysis cost:** 10.5 µs per frame (criterion), about 0.1 % of a core at the hop rate.
- **Engine** (ADR 003): 59 to 61 frames per second, no dropped packets or frames in any run. Latency from a packet's arrival to its frame: p50 7.0 ms, p95 12.3 ms, max 13.8 ms (budget about 50 ms, G12). This excludes WASAPI's own packet (10 ms) and the 43 ms analysis window. Device switch speakers to Bluetooth earphones and back: capture followed with about 0.2 s of silent fill-in frames each time.
- **IPC** (ADR 002): 0 frames lost, 0 out of order. End-to-end delivery jitter p95 9.2 ms, almost all from audio arriving in 10 ms packets; the channel's own share looks within S3's 1 to 2.6 ms (judged indirectly, since frames carry no send time).
- **Visual:** all 339 silent samples (synthetic and live) were exactly transparent. Brightness followed the bass input (correlation 0.88; 0.98 against the glow value). The limiter held back 0 frames at 120 BPM. 60 fps, 0.6 to 1.1 ms of script time per frame.
- **HUD:** pictures of the overlay's own canvases were inspected; found and fixed text that lagged the plots. The owner pressed the hotkey 26 times in two runs; it always toggled.
- **Slider** (ADR 005): the shown frame's age equals the setting plus 23 to 25 ms at every value (165 → 189, 255 → 280, 500 → 523 ms), so the software shifts the picture exactly. The control page's own slider handler was driven end to end by a self-test.
- **Owner's listening checkpoint** (`docs/listening-tests.md`):
  - kicks: the glow lands on them;
  - silence: it fades out well within a second and stays dark;
  - flashing: no trouble;
  - hotkeys and closing the controls window: work;
  - slider with Bluetooth earphones: in sync **between 200 and 250 ms** (judged with the calibration click track, which made it possible at all; the owner cannot narrow it further by feel).

## Open issues and risks

1. **Dense mixes are flat, loud music pins the glow** (owner, 2026-12-07; Nucleya, "Laung Gawacha"). The glow follows how loud the bass band is, not when a kick happens, and levels are absolute. In a dense mix the bass band is loud all the time, so a kick does not stand out, and at loud earphone levels the glow sits at its maximum. This is by design in M1 and is M2's job (per-band AGC and onset detection).
2. **The visual delay is a per-device setting that the owner can only judge to about 50 ms.** Bluetooth adds an unreported 100 to 300 ms after the capture point; our own pipeline adds 23 to 25 ms plus an unmeasured screen delay of one to two frames (17 to 50 ms). The default stays 0; the setting is not saved yet (M5).
3. **GPU cost of a full-screen overlay** (45 to 66 % of the integrated GPU, S1, ADR 001), deferred by the owner. Not re-measured in M1.
4. **Level depends on the output device:** about 24 dB quieter on software-volume speakers than on hardware-volume earphones. On the Bluetooth earphones the click track was slightly too quiet at volume 14 and fine at 20. AGC fixes the level dependence in M2.
5. **The SafetyLimiter is minimal** (ADR 004). The "reduce flashing" setting, red-flash handling, a per-frame luminance cap and measured verification are M5.
6. **Unverified:**
   - the plain-browser dev mode (`npm run dev`) was never opened;
   - per-app capture with Spotify/Electron (M3);
   - on-screen luminance of the glow;
   - CPU and GPU budgets (M5).
7. **Environment:**
   - the repo lives on a FAT32 USB drive. It disconnected once by accident (mid-build; no damage) and once on purpose;
   - `npm audit` reports a critical in the dev-only `cross-spawn` (production dependencies: 0);
   - `cargo deny` failed on new `serde_json` advisories, fixed by bumping it to 1.0.157 in the lockfile.
8. Minor:
   - the first frame after a pause mixes the last 43 ms of the old audio (`docs/ideas.md`);
   - the HUD starts shown, and the default hotkeys are still an open decision (§3);
   - the click track was slightly quiet at earphone volume 14.

## Decisions needed from the owner

1. **Go for M2.**
2. **Calibration as a feature** (optional, no rush): `--calibrate` stays as a dev option. A "Calibrate" button that plays the click track for a few seconds and remembers the delay per output device is parked in `docs/ideas.md` for M5. Say if you want it earlier or not at all.
3. **M2 test material:** the M2 checkpoint needs about 5 varied tracks in `local-corpus/` (G11). Please name which ones, and whether they are MP3, FLAC or WAV, since `symphonia` is only needed for the compressed formats.
4. **A browser for the frame harness:** the M2 harness uses Playwright (Apache-2.0, dev only) driving the Microsoft Edge that Windows already has, so no browser is downloaded. Please confirm that is acceptable.
5. Still open from M0, at any time: whether to reword the §8.1 and §12 M5 GPU budget to match ADR 001 (a CLAUDE.md rules change).

## Proposed M2 tasks

M2 goal (§12): robust levels and onsets: AGC and noise gate, onset detection (`kick`, `snare`, `hat`), the Semantics layer, `viz-cli synth|analyze`, golden tests, Playwright frame harness. **Accept when** the synthetic tests pass, and the owner confirms that bass and kicks "feel right" on 5 varied tracks.

| # | Task | Success criteria |
|---|---|---|
| 1 | `viz-dsp`: per-band and global AGC (slow rise, slow fall, 10 to 20 s) and the noise gate; `agc_gain` and `silent` in the frame | Loud and quiet versions of one signal give similar band levels. Silence stays silent and never blows up. A drop after a quiet build still reads larger than the build (§6.2). |
| 2 | `viz-dsp`: onset detection: half-wave rectified log-spectral flux per band, adaptive median + k·MAD threshold, 50 ms refractory; `kick`, `snare`, `hat` flags | Synthetic drum patterns found within tolerance; no onsets in silence or steady noise. **A kick in a dense bass mix is found** (the owner's finding). |
| 3 | `viz-features`: FeatureFrame v2 (`agc_gain`, `band_onset[6]`, `onset` flags), regenerated TypeScript, size test | Frame stays under 8 KB. Schema version bumped. |
| 4 | `viz-cli synth` and `analyze`; golden feature timelines | Click tracks, kick patterns, sines, noise bursts and silence generate deterministically (`hound`); features reproduce within tolerance. |
| 5 | Renderer Semantics layer (`energy`, `bass`, `punch`, `snareHit`, `hat`, `calm`) and the bass glow driven by `punch` plus relative bass | The glow pulses on kicks, not on steady loudness. It no longer pins on loud music. The SafetyLimiter stays in the path. |
| 6 | Playwright frame harness (`npm run frames`) with `TimelineSource` and explicit time stepping | Deterministic PNGs from a features file. |
| 7 | Listening checkpoint on 5 varied tracks, including Nucleya's "Laung Gawacha" | Owner: bass and kicks feel right, no pinning. Results in `docs/listening-tests.md`. |

Expected new dependencies, all on the §9 allowlist: `hound` (Apache-2.0), Playwright (Apache-2.0, dev only), and later possibly `symphonia` (MPL-2.0, unmodified) for compressed tracks.
