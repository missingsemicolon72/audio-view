# S1. Overlay: transparent, click-through WebGL2 window

- Date: 2026-11-27
- Machine: Windows 11 Pro, build 26300 (26H2); Intel(R) Graphics (ANGLE on Direct3D 11, device 0xA7AB); 12 logical CPUs; WebView2 runtime 157.0.4341.60 (as found on 2026-11-23).
- Displays: `\\.\DISPLAY1` 1920x1200 at 150 % (primary, origin 0,0); `\\.\DISPLAY2` 1920x1080 at 100 % (origin -1920,68).
- Build: release, `cargo tauri build --no-bundle` (Tauri 2.12.7, tauri-plugin-global-shortcut 2.4.1).
- Time box: M0 spike.

## Question

Can Tauri v2 on WebView2 give us a window that is transparent, borderless, always on top and kept off the taskbar, with click-through that works reliably, rendering WebGL2 at 60 fps with premultiplied alpha, correct on high-DPI and multi-monitor setups, at an acceptable CPU/GPU cost?

## Method

- **App** (`src-tauri/`, `ui/src/renderer/`): one overlay window built in Rust with `transparent`, `decorations(false)`, `shadow(false)`, `always_on_top`, `skip_taskbar`, `focused(false)`, and placed on a chosen monitor in physical pixels. A WebGL2 test pattern (`shaders/overlay.frag.glsl`) draws a pulsing glow, a sweeping bar, a magenta alpha ramp, a lime edge frame and coloured corner squares on a fully transparent, premultiplied background. A HUD shows the click-through state, the exit countdown, fps and DPI.
- **Safety (G16, G17)**: click-through defaults to ON; `Ctrl+Alt+Shift+O` toggles it and `Ctrl+Alt+Shift+Q` quits; `--auto-exit-seconds` (default 30) cannot be disabled; every run was announced to the owner first.
- **Measurement**:
  - the page reports frame intervals and its own JS time per frame to the shell, which writes a JSON run report (`--stats-file`);
  - `scripts/observe-overlay.ps1` watches from outside and injects no input. It reads CPU and GPU-engine perf counters summed over the app and its WebView2 child processes, and the window's extended styles. It checks click-through by asking Windows which window a click at the overlay's centre would reach (`WindowFromPoint`), and records whether the overlay is the foreground window;
  - the owner answered a visual checklist.
- **Command (stage 1)**: `audioview.exe --size 720x405 --offset 80,120 --click-through on --toggle-every-seconds 6 --auto-exit-seconds 45 --stats-file out/s1-stage1.json`, with `scripts/observe-overlay.ps1 -DurationSeconds 38` alongside.

## Measurements

### Stage 1: 720x405 window on the primary monitor, click-through flipping every 6 s (2026-11-27)

| What | Result | Source |
|---|---|---|
| Frame rate | 60.00 fps over 2,402 frames | page stats |
| Frame interval | mean 16.67 ms, p95 16.8, p99 17.1, max 18.7; 0 frames over 25 ms | page stats |
| Our JS per frame (update + draw calls, not GPU time) | mean 0.06 ms, p95 0.2, max 0.6 (budget 4 ms) | page stats |
| Context | premultipliedAlpha = true; renderer `ANGLE (Intel, Intel(R) Graphics (0x0000A7AB) Direct3D11 ...)` | page stats |
| DPI | devicePixelRatio 1.5; window placed at physical (120,180), 1080x608, exactly the requested 720x405 logical at 150 % | run report, observer |
| Click-through, mechanical | 11 of 11 samples consistent: with the style ON a click at the centre reached the Terminal behind (`CASCADIA_HOSTING_WINDOW_CLASS`); OFF, it reached the overlay's WebView2 (`Chrome_RenderWidgetHostHWND`) | observer |
| Topmost / visible | 11 of 11 samples | observer |
| Hotkeys registered | both | run report |
| CPU, app + WebView2 processes | mean 1.65 % of all 12 logical CPUs, max 4.3 % | observer |
| GPU, 3D engine | mean 12.9 %, max 14 % | observer |
| Exit | auto-exit after 46 s, exit code 0, no processes left | orchestration |

Owner checklist: desktop visible through transparent parts, no border or title bar: yes. Stays above other windows and is not in the taskbar: yes. Glow and sweep bar smooth, magenta ramp fades into the desktop with no fringe: yes. Click-through matches the HUD and works both ways: yes. Focus: the overlay became the foreground window at about 20 s, and the owner confirmed they had clicked it while click-through was OFF (see findings).

### Stage 2: full primary monitor, click-through ON (2026-11-27)

Command: `audioview.exe --click-through on --auto-exit-seconds 30 --stats-file out/s1-stage2.json`, observer for 25 s.

| What | Result | Source |
|---|---|---|
| Frame rate | 60.00 fps over 1,499 frames | page stats |
| Frame interval | p95 16.9 ms, p99 17.1, max 17.8; 0 frames over 25 ms | page stats |
| Our JS per frame | mean 0.08 ms, max 0.5 | page stats |
| DPI and coverage | canvas 1920x1200 device px at dpr 1.5; window exactly 0,0 to 1920,1200, as requested | run report, observer |
| Click-through, mechanical | 9 of 9 samples: a click at the centre reached the Terminal behind | observer |
| Topmost / visible | 9 of 9 samples | observer |
| CPU, app + WebView2 | mean 2.5 % of all 12 logical CPUs, max 4.8 % | observer |
| GPU, 3D engine | **mean 38 %, max 40 %** | observer |
| Focus | **the overlay was the foreground window in the first sample (t = 5.5 s) although click-through was ON and nothing had clicked it**; not in later samples | observer |
| Exit | auto-exit after 31 s, exit code 0, no processes left | orchestration |

Owner checklist: frame and corner squares exactly on the screen edges: yes. Taskbar stayed visible: yes. Picture sharp: yes. Focus: "No, but I felt like it did" (the observer did see the overlay as foreground in its first sample; see finding 2).

### Stage 3: full secondary monitor (100 %, negative origin), with the focus fix (2026-11-27)

Command: `audioview.exe --monitor 1 --click-through on --auto-exit-seconds 30 --stats-file out/s1-stage3.json`, observer for 25 s. First run with `.focusable(false)`.

| What | Result | Source |
|---|---|---|
| Frame rate | 60.00 fps over 1,499 frames | page stats |
| Frame interval | p95 16.9 ms, p99 17.1, max 17.3; 0 frames over 25 ms | page stats |
| Our JS per frame | mean 0.06 ms, max 0.3 | page stats |
| DPI and coverage | dpr 1.0, canvas 1920x1080; window at -1920,68, size 1920x1080, exactly the monitor | run report |
| Click-through, mechanical | 9 of 9 samples: a click at the centre reached the Terminal behind | observer |
| Focus | **0 of 9 samples foreground; `WS_EX_NOACTIVATE` present in every sample** (fix works) | observer |
| Topmost / visible | 9 of 9 samples | observer |
| CPU, app + WebView2 | mean 1.9 % of all 12 logical CPUs, max 3.1 % | observer |
| GPU, 3D engine | mean 33 %, max 36 % | observer |
| Exit | auto-exit after 31 s, exit code 0, no processes left | orchestration |

The observer reported this window's rectangle as -2880,102 to 0,1722, which is the true rectangle scaled by 1.5. That came from the observer being only system-DPI-aware (the primary monitor is at 150 %), not from the app. Fixed afterwards: the observer now asks for per-monitor-v2 DPI awareness.

Owner checklist: frame and corner squares exactly on the external monitor's edges: yes. Taskbar stayed visible: yes. Picture sharp: yes. Focus: not checked in this stage.

### Stage 4: hotkeys, owner pressing them (2026-11-27)

Command: `audioview.exe --size 720x405 --offset 80,120 --click-through on --auto-exit-seconds 30 --stats-file out/s1-stage4.json`, observer every 0.5 s.

| What | Result | Source |
|---|---|---|
| Toggle hotkey (`Ctrl+Alt+Shift+O`) | 14 presses between 16.8 s and 22.4 s, every one applied, the fastest two 145 ms apart | run report, app log |
| Quit hotkey (`Ctrl+Alt+Shift+Q`) | quit at 25.8 s, before the 30 s timer; clean exit, code 0; run report written | app log |
| Click-through, mechanical | 11 samples (9 ON, 2 OFF), 0 mismatches | observer |
| Focus | 0 samples foreground | observer |
| Window rectangle (per-monitor-aware observer) | 120,180 to 1200,788, as requested at 150 % | observer |

Owner checklist: the HUD flipped with each `O` press, though the owner noticed a slight delay between the keypress and the text change (see finding 7). `Q` quit instantly. Focus stayed where it was: yes (first focus check with the fix in place).

### GPU diagnostics: where does the full-screen GPU cost go? (2026-11-27)

Five runs back to back, with 3 s pauses, so GPU clocks and temperature were comparable. Every overlay run covered the full primary monitor (1920x1200 at 150 %) with click-through ON and auto-exit at 25 s, observed for 20 s. "App" is the overlay process plus its WebView2 child processes; "DWM" is Windows' desktop compositor; "System" is the 3D-engine sum over all processes. All figures are means of the 3D-engine utilisation counters.

| Run | App 3D % | DWM 3D % | System 3D % | Canvas | Frames |
|---|---|---|---|---|---|
| Baseline before, no overlay | n/a | 0.3 | 1.0 | n/a | n/a |
| Test pattern, full resolution | 38.6 | 27.0 | 66.4 | 1920x1200 | 60.00 fps, 0 missed |
| Blank: clear to transparent only, full resolution | 19.6 | 24.3 | 44.8 | 1920x1200 | 60.00 fps, 0 missed |
| Test pattern at 50 % render scale | 21.6 | 26.0 | 48.3 | 960x600 | 60.00 fps, 0 missed |
| Baseline after, no overlay | n/a | 0.6 | 1.6 | n/a | n/a |

Commands: `audioview.exe --click-through on --auto-exit-seconds 25 --stats-file out/s1-diag-<run>.json [--render blank | --render-scale-percent 50]`; baselines with `scripts/observe-overlay.ps1 -NoOverlay`.

What this shows:

- **Most of the cost is not our shader.** Drawing nothing still costs about 20 % in WebView2 and about 24 % in DWM, which is roughly 44 points of the whole GPU above the 1 % baseline. That is the price of presenting a full-screen transparent web surface and blending it over the desktop 60 times a second.
- **Our shader adds about 19 points at full resolution and about 2 at half resolution**, so render scale is an effective lever for the visual's own cost, but it does not touch the floor.
- **Cost grows with the area covered**: the 720x405 window in stage 1 cost about 13 % in the app.

## Result

**Functionally, S1 passes on this machine.** The window is transparent, borderless, always on top and off the taskbar. Click-through is reliable, so the Win32 fallback is not needed. It renders WebGL2 at a steady 60 fps with premultiplied alpha, is placed exactly on monitors at 150 % and 100 % (including a negative origin), never takes focus (after the fix in finding 2), and both hotkeys and the auto-exit work.

**On performance, S1 shows a large gap against §8.1.** A full-screen overlay at 60 fps costs about 45 to 66 % of this integrated GPU in total (app plus DWM), against a target of under 10 %, and about 44 points of that is the WebView2 and compositing floor rather than our drawing. With this architecture the target cannot be met at full screen and 60 fps. It may be reachable with a lower frame rate when the music is calm or silent, smaller overlay regions, and a reduced render scale. Whether that is enough, or the fallback in §12 (a native renderer behind the same `FeatureFrame` interface) is needed, is an owner decision; the floor of a native renderer, which still needs DWM blending, has not been measured.

## Decision

The owner chose to accept S1 and keep the WebView2 renderer, settling GPU cost at a later stage (2026-11-30). See `docs/decisions/001-keep-webview2-renderer-despite-gpu-cost.md`.

## Findings and follow-ups

1. **GPU use is far above the §8.1 target, and mostly not because of our drawing** (see the GPU diagnostics). In the app alone it was about 13 % for a 1080x608 window and about 33 to 40 % full screen. Including DWM, a full-screen overlay costs 45 to 66 % of the whole GPU, against a target of under 10 %. Levers measured so far: render scale (half resolution removes about 17 points of the visual's own cost). Levers not yet tried: a lower frame rate when calm or silent (§7.2 already plans idle throttling), smaller overlay regions, and WebView2/ANGLE settings. Engine utilisation is relative to the GPU's current clock, so absolute numbers on an iGPU are approximate, but the ratios between runs taken minutes apart are meaningful.
2. **The overlay took keyboard focus when it was shown (stage 2), and when the owner clicked it with click-through OFF (stage 1).** `focused(false)` on the builder only covers creation; the later `show()` uses `SW_SHOW`, which activates the window (tao 0.37.3, `window_state.rs`). This conflicts with G16 for the "shown" case. **Fixed after stage 2** by adding `.focusable(false)` to the window builder, which makes Tauri set `WS_EX_NOACTIVATE`, so the overlay can never become the foreground window. To be verified in stage 3.
3. **Tauri issue #11461 (click-through failing for webview windows) did not reproduce here.** On Windows 11 build 26300 with Tauri 2.12.7, the WebView2 child windows were skipped by hit-testing whenever click-through was ON, so the `WS_EX_LAYERED | WS_EX_TRANSPARENT` fallback is not needed on this machine. Unverified on Windows 10.
4. `--monitor N` with N out of range exits with Tauri's panic message ("Failed to setup app: ... only 2 monitor(s) found") instead of a tidy error. Cosmetic.
5. On exit, WebView2 logs `Failed to unregister class Chrome_WidgetWin_0. Error = 1412`. It looks like harmless shutdown noise, with no visible effect (unverified).
6. The observer's first attempt could not find the window by its title, although the title later read back as "AudioView overlay"; the cause is unconfirmed. It now finds the window by process id.
7. **The HUD text lags the toggle hotkey slightly** (owner, stage 4). The likely cause is that the HUD only redraws every 250 ms (`HUD_INTERVAL_MS`), not the click-through switch itself, which the app log records the moment the key is pressed (unverified: no latency was measured end to end). Easy fix when the real HUD is built: redraw on the state event.

## Unverified

- GPU-engine percentages are read from Windows perf counters and may not match Task Manager's GPU column exactly. Samples were about 2.6 s apart (11 samples in 38 s), because each counter query is slow.
- Behaviour on Windows 10, on other GPUs, and with per-monitor DPI changes while the window is open.
