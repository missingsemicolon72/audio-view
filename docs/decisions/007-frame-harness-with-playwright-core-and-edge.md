# 007. The frame harness: the real renderer page, stepped by hand in the installed Edge

- Status: accepted
- Date: 2026-12-09

## Context

§11.4 asks for deterministic frame capture, so that the visuals can be checked against the features without ears. Claude cannot see the overlay on the owner's desktop, and a live run depends on a real capture, a window on the desktop and wall-clock timing. We want pictures and numbers that depend only on a features file.

The owner approved Playwright for this, driving the Microsoft Edge that is already installed (no browser download), as a dev tool only.

## Decision

- `npm --prefix ui run frames -- --features out/features.json --out out/frames` (`ui/scripts/frames.mjs`) starts the Vite dev server on 127.0.0.1 (loopback only, first free port from 5273; 1420 is left to `cargo tauri dev`), opens the renderer page in headless Edge with `?harness`, feeds it the frames of a `viz-cli analyze` file, and steps it frame by frame. It closes the browser and the server when it ends or after `--timeout-seconds`.
- It uses `playwright-core` (Apache-2.0, no dependencies, no install step), not the full `playwright` package, so nothing is downloaded. Edge is started with `channel: "msedge"`, or `--edge-path`.
- In `?harness` mode (plain browser only, never inside the Tauri app) `main.ts` runs its own render loop function once per step with an explicit page time, from a `TimelineSource` over the loaded frames: no `requestAnimationFrame`, no wall clock. So the harness exercises the real Semantics, visual, SafetyLimiter and shader path, and the HUD shows fixed text instead of timings.
- The page side lives in `harness.ts` (browser parts) and `harness-model.ts` (pure parts, unit-tested); it is a lazily loaded chunk of about 6 KB.
- Output in the chosen folder: a PNG of the page for every chosen frame, `sheet.png` (small pictures of them on one sheet, so one image shows many frames), `trace.png` (bass, punch and glow over the whole file with the drum events), `trace.json` (one row per frame, including the alpha really drawn on the canvas) and `summary.json`, printed as lines marked `OK` or `CHECK`.
- `CHECK` means look at it, not that something broke (a fast kick train legitimately hits the flash limiter), so the exit code is 0. It is 1 for bad input, a page error, or a browser that cannot start.

## Consequences

- Two runs on the same file gave byte-identical pictures, `trace.json` and `summary.json` on the owner's machine (Intel GPU, ANGLE with Direct3D11). Other GPUs may differ in pixels, so the pictures are for looking at and the numbers are for comparing.
- A broken mapping shows up as numbers: with the Semantics layer made to ignore kicks, the run reported 0 of 24 kicks lit the glow.
- It checks features → Semantics → glow → pixels. It does not check live capture, the IPC path and jitter buffer, display latency or the real GPU cost of the overlay.
- It needs Edge on the machine. It is not run in CI; the helper tests (`ui/scripts/frames-lib.test.mjs`) and the Vitest tests are. A CI smoke run on `windows-latest` (Edge is preinstalled there) is possible later (docs/ideas.md).
- `TimelineSource` does not carry events across skipped frames (ADR 006), so the harness always steps every frame; `--every` only chooses which frames are photographed.
- The pictures are of the page only, never of the desktop (G2). The dev server and the browser are loopback-only tools, not app code (G5).
