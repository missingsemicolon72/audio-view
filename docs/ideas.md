# Ideas

Parked ideas that fall outside the current milestone (guardrail G19). Nothing here is approved work. Add a line, a date, and which milestone it might belong to.

| Date | Idea | Possible milestone |
|---|---|---|
| 2026-11-23 | Define "capture to FeatureFrame" latency precisely for G12 (window centre vs window end), given the 2048-sample STFT (about 43 ms at 48 kHz) and the 8192-sample chroma window (about 170 ms). | Before M2 |
| 2026-12-08 | Onset events last one analysis frame (94 per second) but the engine sends 60 frames per second, so a naive thinning drops about a third of the events. The engine pipeline must carry any `kick`, `snare`, `hat` and band onset strength from skipped frames into the next frame it sends (M2 task 3). | M2 |
| 2026-12-08 | Known limits of the drum sorting, all measured on synthetic drums only (G11): a hat that lands exactly on a snare is reported as the snare; a kick and a snare together are reported as the kick, plus a snare only if the low-mid and mid levels stay flat; a snare in a bass-heavy mix with very quiet mids may be missed. Real tracks decide whether any of this matters; the thresholds (`onset_*` in `DspConfig`) are starting points. | M2 task 7 |
| 2026-12-08 | The onset detectors cost 14 µs per analysis frame (6 median/MAD calculations over one second of history). If that ever matters, the median and MAD can be updated every few frames instead of every frame. | Only if needed |
| 2026-12-07 | Turn `--calibrate` into a "Calibrate" button in the control window that plays the click track for a few seconds and saves the chosen delay per output device, so the visual delay is set once for the earphones and once for the speakers. | M5 |
| 2026-12-04 | Add `eslint-plugin-react-hooks` once the control window has more than one hook-using component, and consider `npm audit fix` for the dev-only `cross-spawn` finding as its own small change. | M5 |
| 2026-12-03 | The debug HUD starts shown in M1 dev builds (`--hud off` hides it). Before any release it should start hidden, and the default global hotkeys (O, H, Q with Ctrl+Alt+Shift) are still an open decision (§3). | M5 |
| 2026-12-03 | `--snapshot-dir` pictures (own canvases over a dark stand-in background) cover what Claude needs to look at in M1. The M2 Playwright frame harness may replace them for browser-mode captures. | M2 |
| 2026-12-01 | After a silence gap, clear the analysis window (or push zeros) before the first new packet, so the first frame after a pause does not mix in the last 43 ms from before it (ADR 003). Only if it shows as a flicker when music resumes. | M2 |
| 2026-12-01 | Zero-pad the 2048-sample window to a 4096 or 8192 FFT, so the low end of the 64-bin spectrum (below about 200 Hz, where FFT bins are 23 Hz apart) is interpolated more finely and low tones are placed more exactly. It costs about 2 to 4 times the FFT work, which is still small. Only worth it if bar visuals look wrong in the low end. | M6 (spectrum bars visual) |
