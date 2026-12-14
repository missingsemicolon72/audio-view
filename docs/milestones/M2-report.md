# M2 milestone report: robust levels and onsets

- Date: 2026-12-14
- Status: **built and tested; the owner's listening criterion is not met.** Closed by the owner's decision on 2026-12-14 (continue with M3, then M4). Waiting for the owner's go for M3.
- Accept criteria (CLAUDE.md §12):
  1. Synthetic-signal tests pass: **met.**
  2. The owner confirms that bass and kicks "feel right" on 5 varied tracks: **not met.** One track was heard (four runs, Laung Gawacha). The glow followed the bass hits but not the beat the owner expects, and the other four tracks were not heard. See "The listening checkpoint".

## What was built

| Area | Deliverable |
|---|---|
| Analysis | `viz-dsp`: per-band automatic level adjustment (AGC: rise 10 s, fall 20 s, 24 dB span, reference 0.5) with a -60 dBFS noise gate; onset detection per band (log spectral flux, median + 6·MAD threshold, 50 ms refractory) sorted into `kick`, `snare` and `hat`; shared synthetic signals (`synth`, `scenes`) so tests, the CLI and the golden files describe the same audio |
| Features | FeatureFrame v2: AGC gain, per-band onset strengths, onset flags (worst case 1489 bytes, under the 8 KB limit); the engine carries events across the 94 to 60 frames-a-second thinning so none is lost |
| CLI | `viz-cli synth` (9 presets, with true hit times) and `analyze` (wav, mp3, m4a/AAC, flac and ogg through `symphonia`; features only, never audio); 9 golden feature summaries (about 17 KB) with tolerance tests |
| Renderer | Semantics layer (`bass`, `punch`, `snareHit`, `hat`); event delivery that survives skipped and repeated frames (ADR 006); the bass glow as a pulse over a swell, still through the SafetyLimiter; HUD lines for events and feel |
| Frame harness | `npm run frames`: the real renderer page stepped frame by frame in the installed Edge (`playwright-core`, nothing downloaded), with a picture sheet, a spectrogram trace with the events marked, per-frame numbers and `OK`/`CHECK` summary lines; byte-identical across runs (ADR 007) |
| Dev options | `--flash-limiter off` (owner-requested, default on, announced on the HUD and the console, ADR 004 update) |
| Rules and docs | CLAUDE.md §4.1 and §10; ADRs 006 and 007 (and updates to 004 and 006); `docs/tuning-log.md`, `docs/dependencies.md`, `docs/listening-tests.md`, `docs/ideas.md` |

Deviations from the plan: the Semantics values `energy` and `calm` were not built (nothing uses them yet; G19). `punch` follows every low-end hit, not only the hits the kick rule accepts (ADR 006 update, below).

## Evidence

- **Tests:** 310 passing: 148 Rust (27 app, 17 + 2 capture, 19 + 3 + 3 CLI, 49 + 9 DSP, 11 engine, 8 features), 120 Vitest, 42 Node script tests. `fmt`, `clippy -D warnings`, `cargo deny` (advisories, bans, licences, sources), `tsc`, ESLint, Prettier, the production build, the npm licence check (173 packages) and the G6 guard (160 files) pass.
- **Onsets on synthetic drums:** kicks, snares and hats found once and within 30 ms; a kick in a dense bass mix found 20 of 20 with no strays; nothing in silence or steady sounds. A mutation of the threshold made the golden test fail with six named differences.
- **Analyzer cost:** 78.9 µs per hop (criterion, three runs), 0.74 % of one core at 94 hops a second, against the 5 % budget (§8.1). Measured on battery power ("Balanced", 1385 of 2200 MHz). An earlier figure was 24.1 µs; the same benchmark on the Task 3 commit gives 82 µs now, so the code did not get slower and the earlier figure most likely came from a different power state (not proven).
- **Live runs (four, 2 to 4 minutes each, Bluetooth earphones):** engine latency p50 7.0 to 7.2 ms and p95 12.1 to 12.4 ms (budget about 50 ms, G12); the page at 60.0 frames a second with 1.2 to 1.4 ms of script per frame; 0 frames or packets dropped, 0 capture errors, 0 restarts, 0 bad messages; onset events arrive over the real capture and channel path.
- **Frame harness:** two identical runs gave byte-identical pictures, trace and summary on this machine (Intel GPU, Direct3D11). With the Semantics layer deliberately broken the harness reported 0 of 24 kicks lighting the glow.
- **Real track, offline** (`laung-gawacha.mp3`, decoded by `symphonia`): 213.9 s, 12,833 frames, 191 kicks, 326 snares, 407 hats, against 189, 294 and 344 in the first live run, so the offline analysis reproduces what the app saw. The sub and bass bands fired 782 onsets, of which only 191 were called kicks; 451 of the rest were bass-only and as strong as the kicks (median 0.55 against 0.59). From 60 to 73 s there is a bass hit about every 0.3 s and no kick event at all.

## The listening checkpoint

What was tried and what it showed, in order (details in `docs/listening-tests.md`):

1. **Run 1:** the glow was inconsistent: heard 4 flashes, saw 3, 5 or 6; flashes on non-kick sounds; some kicks missed. The owner could not tell delay from fault.
2. **Cause, found offline:** the kick rule (a steep spectral tilt, tuned on synthetic drums) rejects bass notes and 808s in a dense mix, and the glow followed those only through a slow swell. The delay was ruled out for the counts (the calibration of 200 to 250 ms puts timing within about 25 ms).
3. **Fix:** `punch` now starts on any low-end hit (a bass or sub onset that is a kick or stands alone), with a 100 ms dead time, and the swell is smaller (0.2). On that track the glow now starts 492 pulses (was 190), and 361 reach 0.6 or more (was 160).
4. **Runs 1b, 1c, 1d:** 1b had the slider mostly at 0 ms (it is not saved between runs), so it could not be judged; 1c ran at 225 ms; 1d ran at 225 ms with the flash limiter off. Switching the limiter off "didn't make much difference", although the flashes were more frequent.
5. **The owner's expectation:** a human-like feel is a flash at the beats, which can be made of any instrument. That is right, and it is not what M2 builds. On this track the beat is 92 BPM (1.5 a second; 46 and 180 BPM are its half and double time), while the glow follows about 3.5 bass hits a second in the loud sections, 2.3 times the beat. That explains "heard 4, saw 5 or 6" better than detection errors do. Tempo and beat tracking is M4 (§6.4).

## Open issues and risks

1. **The glow follows low-end hits, not the beat.** It will keep feeling too busy on tracks like Laung Gawacha until M4. The owner chose to build M3 first.
2. **G11 is not satisfied:** the onset thresholds were tuned on synthetic drums and checked on one real track. Tracks 2 to 5 (Doobey, Besharam Rang, Ek Din Pyaar, 3:59 AM, Choo Lo, Ilahi, Alag Aasmaan, Phir Le Aya Dil) are not in `local-corpus/` yet, so nothing was checked on them.
3. **The flash limiter holds back about 7 % of the frames on this track** (bass hits up to 4 a second against at most 3 flashes). It is conservative: it treats a glow change of 0.1 as a 10 % luminance change. Showing the strongest hits and softening the rest needs the beat (M4); a limiter judged on measured luminance is M5 (`docs/ideas.md`). Loosening it needs the owner's decision and measurements.
4. **The visual delay is not saved:** every launch starts at 0 ms, so a run has to pass `--visual-delay-ms 225` or the slider has to be set (M5).
5. **Known limits of the drum sorting** (`docs/ideas.md`): a hat on a snare is called the snare; a synthetic full beat starts 2 weak extra bass pulses in 12 s; a synthetic click track is mostly missed because of the low threshold floor.
6. **Unverified:**
   - mp3 and m4a decoding beyond one mp3 (analysis uses the file's own sample rate, 44.1 kHz here, while the live app captures at 48 kHz; the counts agree but are not identical);
   - GPU cost of a full-screen overlay (ADR 001, not re-measured) and the display's own latency;
   - per-app capture with Spotify or another Electron app (M3; not installed on this machine, S2).
7. **Environment:**
   - `npm audit` reports a critical in the dev-only `cross-spawn` and a low in `minimatch`, both pulled in by ESLint (production dependencies: 0); parked;
   - `cargo deny` had warned about yanked `serde` 1.0.229 and `pin-project-lite` 0.2.18; both were updated in the lockfile (4 packages);
   - the owner removed the `Read(./local-corpus/**)` deny rule from `.claude/settings.json`, so it shows as changed in the working tree.

## Decisions needed from the owner

1. **Go for M3** (proposed tasks below).
2. **Tracks 2 to 5 into `local-corpus/`** at any time. They are not needed for M3, but M4 should be judged on varied music (G11); a slow or rubato one matters for the fallback.
3. **The `--flash-limiter off` dev option:** keep it (it always starts on, nothing persists it) or remove it. Default: keep.
4. **The `.claude/settings.json` change:** it will be committed with `git add .`. Say if you want the corpus rule back.
5. **For M3's check:** a browser tab playing audio is enough for Chrome or Edge. Spotify (or another Electron app) is not installed; whether to install one for the check is yours to decide.

### Decisions taken (2026-12-14)

1. M3 next, then M4 (the owner chose this over putting M4 first). The go for M3 is still to be given.
2. Tracks 2 to 5 will be added to `local-corpus/` in M4, when they are needed.
3. The `--flash-limiter off` dev option stays; the limiter is on by default.
4. The `.claude/settings.json` rule removal is committed separately, before the other changes.
5. Whether to install Spotify or another Electron app for the M3 check is decided in M3.

## Proposed M3 tasks

M3 goal (§12): per-app capture: session enumeration, source picker UI with activity meters, include-tree process loopback, auto-reattach, graceful fallbacks and messages. **Accept when** selecting a browser or Spotify captures only that app, and closing and reopening it reattaches.

The capture side already works from the S2 spike (process-tree loopback by pid, the build 20348 check, auto-reattach by executable name polled once a second, Chrome tabs arriving mixed); M3 builds the parts the owner can see.

| # | Task | Success criteria |
|---|---|---|
| 1 | `viz-capture`: list the processes that own audio sessions on the render endpoints (`IAudioSessionManager2`), group them by the root of their process tree and join them with top-level window titles; read-only, nothing about audio state is changed (G3) | A list such as "All audio from Chrome", "Spotify", with executable name and title. The grouping logic is a pure function with unit tests. `unsafe` only in `viz-capture`, with `// SAFETY:` comments (G9). |
| 2 | Activity meters: peak level per session (`IAudioMeterInformation`), about 10 times a second | The picker can show which app is making sound. Levels only (G1). |
| 3 | `viz-engine`: change the source while running (system mix or one app by executable name), reattach by name while the app is gone, and report a status (capturing, waiting for audio from X, detached, fell back) | Switching leaves the frame clock monotonic and the renderer fed. Falls back to the system mix with a message when the build is below 20348 or the app cannot be captured (naming the process). Tested with fake sources. |
| 4 | Shell: commands to list and select a source, a status event, and `--source-app <exe>` for scripted runs; Tauri permissions only for the control window | Selecting an app from the command line captures only that app. |
| 5 | Control window: the source picker (React) with activity meters, the "All audio from <App>" wording (not "this window"), a status line and the "exclusive-fullscreen games hide overlays" and "browser tabs arrive mixed" notes | Rendered and tested with Vitest; the picker never touches the microphone (G2). |
| 6 | Live check with the owner: pick the browser while something else also plays; close and reopen the app | Only the chosen app drives the glow; the picker's meters match; closing the app shows "waiting", reopening reattaches. Numbers from the run report. |

Expected dependencies: the `windows` crate (MIT OR Apache-2.0) with the audio-session features for tasks 1 and 2, inside `viz-capture` but outside the capture callback. As `viz-capture` is the real-time crate, I will ask before adding it (§2.1). `sysinfo` (MIT, named in §9) may help with the process tree.
