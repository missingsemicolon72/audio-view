# M0 milestone report: foundations and risk spikes

- Date: 2026-11-30
- Status: **complete**. Waiting for the owner's go before M1 (§12 gate).

## What was built

| Area | Deliverable |
|---|---|
| Repo hygiene | `.gitignore`, `.gitattributes` (LF), `LICENSE` (MIT, "Vijay") and `LICENSE-APACHE`, `docs/` skeleton |
| Rules | CLAUDE.md: project name, standing-approval policy and routine config edits (§2.1), commands (§10), licence allowlist plus BlueOak-1.0.0 and 0BSD (§9). Project `.claude/settings.json` (owner-managed). |
| Rust workspace | `rust-toolchain.toml` (1.100.0); workspace lints forbid `unsafe` everywhere except `viz-capture`, which must document every block (G9; proven by negative tests) |
| Licence and hygiene guards | `deny.toml` (§9, with negative tests); `scripts/check-npm-licenses.mjs` (SPDX-aware); `scripts/check-tracked-files.mjs` (G6) |
| UI scaffold | Vite 8, TypeScript 6 (strict), ESLint 10 (no `any`), Prettier, Vitest 5 |
| S1 overlay | `src-tauri/` shell: transparent, topmost, non-activating overlay, click-through hotkey, quit hotkey, auto-exit, run report. WebGL2 premultiplied test pattern and HUD. `scripts/observe-overlay.ps1` (read-only external observer). |
| S2 capture | `crates/viz-capture`: `run_capture` (system-mix and process-tree loopback, allocation-free loop) and `LevelMeter`; examples `s2_capture` and `s2_tone` |
| S3 IPC | `src-tauri/src/ipc_test.rs` sender; page-side timing and `ipc-stats.ts` summariser |
| CI | `.github/workflows/ci.yml`: `windows-latest`, no containers, actions pinned to SHAs, 15 check steps |
| Decisions | ADR 001 (keep the WebView2 renderer despite GPU cost), ADR 002 (FeatureFrames as JSON over a Channel, under 8 KB) |

## Evidence

- **Tests:** 67 passing: 20 Rust (14 app, 6 capture), 14 Vitest, 33 Node script tests.
- **CI:** all 15 workflow steps pass locally, in workflow order, from a clean `npm ci`. The workflow itself has not run on GitHub yet; it runs on the next push.
- **S1** (`docs/spikes/S1-overlay.md`):
  - 60.00 fps with no missed frames at full screen;
  - correct placement at 150 % and 100 % DPI, including a negative-origin monitor;
  - click-through correct in every sample (the Win32 fallback is not needed);
  - focus theft found and fixed (`WS_EX_NOACTIVATE`);
  - owner checklist all yes.
  - GPU cost is 45 to 66 % at full screen (see open issues).
- **S2** (`docs/spikes/S2-capture.md`):
  - system-mix and per-app capture both work in real time;
  - an idle app delivers silence;
  - a known tone is measured to the dB (-29.0 dBFS RMS / -26.0 dBFS peak);
  - other apps stay isolated;
  - auto-reattach works;
  - Chrome tabs arrive mixed (owner test).
- **S3** (`docs/spikes/S3-ipc.md`):
  - 3,600 of 3,600 frames delivered in every run;
  - jitter p95 0.95 to 2.6 ms against a 5 ms target;
  - on mains power, a 60 Hz stream costs no render frames.

## Open issues and risks

1. **GPU cost of a full-screen overlay**: 45 to 66 % of the integrated GPU against a 10 % target (S1). Deferred by the owner (ADR 001). M5's "budgets in §8.1 met" still reads as before.
2. **System-mix level depends on the output device**: 24 dB quieter on software-volume devices at 20 %, full level on hardware-volume devices (S2, finding 4). Needs an answer in M2 (AGC and noise gate).
3. **System-mix loopback sends nothing during silence** (S2, finding 1). The M1 engine must produce silent frames itself, or the visuals freeze.
4. **On battery the renderer is held at 40 fps** (S3, finding 3). Animations must use `dt` (§7.1). M5 measurements must record the power state.
5. **Unverified:** Spotify and Electron per-app capture (not installed); behaviour on Windows 10; the first CI run on GitHub.
6. Minor:
   - the HUD text lags the toggle hotkey by up to 250 ms;
   - an out-of-range `--monitor` exits with a panic message;
   - the repo lives on a FAT32 USB drive, so local builds use an NTFS target folder.

## Decisions needed from the owner

1. **Go for M1.**
2. Optional, at any time: whether to reword the §8.1 / §12 M5 GPU budget to match ADR 001. This is a CLAUDE.md rules change.

## Proposed M1 tasks

M1 goal (§12): system-mix capture, then STFT, 6 bands and spectrum, then IPC, driving one bass-reactive shader, plus a debug HUD and a control window with the visual-delay slider. **Accept when** playing music visibly drives the shader, silence is dark, and the slider shifts sync.

| # | Task | Success criteria |
|---|---|---|
| 1 | `viz-features`: FeatureFrame v1 (the M1 subset of §4.3: `schema_version`, `t`, `seq`, level, `bands[6]`, `spectrum[64]`, `silent`) with `ts-rs` export to `ui/src/shared` | Generated TS compiles. A test shows a full frame serializes to under 8 KB (ADR 002). |
| 2 | `viz-dsp`: STFT (Hann, 2048 / 512 at 48 kHz, `realfft`), 6 band energies, 64 log-spaced bins | Synthetic sines land in the right band and bin. Deterministic output (G13). |
| 3 | `viz-engine`: capture thread into an SPSC ring buffer, analysis thread, frames at about 60 Hz. Silent frames when WASAPI sends nothing. Follows default-device changes and recovers from invalidated devices (§5). | No allocation in the capture path. Drops rather than blocks. A device switch mid-run keeps frames flowing. Capture-to-frame latency measured (G12). |
| 4 | `src-tauri`: stream FeatureFrames over a `Channel` into the overlay, keeping the hotkeys and auto-exit | Frames arrive at about 60 Hz with jitter within S3's numbers |
| 5 | Renderer: `FeatureSource` (Live, plus a Timeline stub), jitter buffer with visual delay, bass-reactive shader (premultiplied, driven by `dt`) | Silence renders dark. Bass visibly drives the shader (frame-capture check). |
| 6 | Debug HUD: bands, spectrum, level, silent flag, fps, delay | Shown and hidden by hotkey |
| 7 | Control window (React): visual-delay slider, 0 to 500 ms | The slider shifts the visual timing live |
| 8 | Listening checkpoint with the owner | The owner confirms music drives the shader, silence is dark, and the slider shifts sync |

Expected new dependencies, all on the §9 allowlist: `ts-rs`, `realfft`/`rustfft`, `rtrb` (choice recorded in an ADR), `serde`, and React for the control window.
