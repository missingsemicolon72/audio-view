# S2. Audio capture: system mix and per-app loopback

- Date: 2026-11-30
- Machine: Windows 11 Pro, build 26300 (26H2). Default output device: **"DELL S2421HN (HD Audio Driver for Display Audio)"** (the external monitor's audio, not the built-in speakers), master volume -24.4 dB (20 % on the slider), **muted**, software volume (no hardware volume support). Read-only check with a throwaway scratch script calling only `IAudioEndpointVolume` getters; nothing was changed (G3).
- Crates: `wasapi` 0.28.0 (MIT), `windows-version` 0.100.0; spike code in `crates/viz-capture`.
- Time box: M0 spike.

## Question

Can we capture (a) everything the system plays and (b) one application's process tree, through WASAPI loopback in shared mode, with real-time delivery? Specifically (CLAUDE.md §12 S2):

- the build ≥ 20348 check;
- silence when the target app is idle;
- whether Chrome's tabs arrive mixed;
- Spotify/Electron behaviour;
- auto-reattach.

## Method

- `viz_capture::run_capture(source, stop, sink)`: event-driven shared-mode loopback, float32 stereo at 48 kHz with auto-conversion. Buffers are allocated once before the stream starts; the loop does no allocation, locking or logging (G9). `Source::SystemMix` opens the default render device for capture (loopback); `Source::Application { pid, include_tree }` uses process loopback.
- `examples/s2_capture.rs` prints RMS and peak in dBFS per interval, plus packet and frame counts. Only levels are computed; no samples are stored, written or logged (G1). `--source exe:NAME` targets the root process of that executable (a process whose parent has a different name), and `--reattach` waits for the app to restart.
- `examples/s2_tone.rs` plays a quiet sine (default 440 Hz at about -26 dBFS, hard cap -14 dBFS) on the default output in shared mode, as a known signal. It never changes volume, mute or device.

## Measurements

### Silent checks (no sound played)

| Check | Result |
|---|---|
| Build check | build 26300, so per-app capture is supported. `supports_process_loopback` is unit-tested at 19045, 20347, 20348 and 26300. |
| System mix, nothing playing (8 s) | **WASAPI delivered no packets at all** (16 of 16 intervals). The capture event never fired. |
| Per-app, `explorer.exe` (idle) | Attached. A **continuous stream at real time** (about 48,000 frames/s, about 100 packets/s of about 10 ms) of **exact zeros** (-120 dBFS). Not flagged silent by WASAPI. |
| Per-app, Chrome root process (pid 10232; 48 `chrome.exe` processes), nothing playing | Attached; the same real-time stream of zeros. |

Commands: `s2_capture --source system --seconds 8 --interval-ms 500`; `s2_capture --source exe:explorer.exe --seconds 5 --interval-ms 500`; `s2_capture --source exe:chrome.exe --seconds 6 --interval-ms 1000`.

### Known signal (test tone), 2026-11-30

`s2_tone` played 440 Hz at -26.0 dBFS peak, so the expected RMS is -29.0 dBFS, on the default output (the Dell display audio, muted, at -24.4 dB). The owner was warned one message ahead.

| Test | What was captured | Result |
|---|---|---|
| T1: system mix, tone 6 s | `--source system` | Packets started about 0.5 s after the tone started. Steady **-53.4 dBFS RMS / -50.4 dBFS peak**, which is **exactly 24.4 dB below the digital level, the master volume**. Silent-flagged packets and data-discontinuity flags around the start and end (1 + 12 silent, 8 discontinuities), then no packets again once the tone ended. |
| T2: per-app, tone player | `--source exe:s2_tone.exe` | **-29.0 dBFS RMS / -26.0 dBFS peak**, the exact digital level, so before the volume slider and mute. Real time: about 24,000 frames per 0.5 s. |
| T2: per-app, Chrome, at the same time | `--source exe:chrome.exe` | -120 dBFS throughout: **the tone did not leak into another app's capture** (isolation). |
| T2: system mix, at the same time | `--source system` | -53.4 dBFS, matching T1. |
| T3: auto-reattach, tone 5 s, gap 4 s, tone 5 s | `--source exe:s2_tone.exe --reattach` | Waited, **attached** to the first tone process, signal at -29.0 dBFS, **detected the exit**, waited about 4 s, **reattached** to the new process (new pid) and got the signal again. 2 attachments, 0 discontinuities. |

All processes exited by themselves; nothing was left running.

### Chrome with several tabs, 2026-11-30

The owner had two YouTube tabs open, both paused, and followed the script: play A, about 8 s later also play B, about 8 s later pause A, about 8 s later pause B. Chrome's root process (`--source exe:chrome.exe`) and the system mix were captured at the same time for 45 s, with a level line every second. By then the owner had connected Bluetooth earphones, which had become the default output.

| Time | Chrome per-app RMS | System mix RMS | Matches |
|---|---|---|---|
| 0 to 6.5 s | -120 dBFS (zero stream) | no packets | both paused |
| about 7 to 19 s | -29 to -43 dBFS | -25 to -43 dBFS | tab A only |
| about 19 to 34 s | -22 to -25 dBFS (higher) | -22 to -25 dBFS | A and B together |
| about 34 to 42 s | -17 to -28 dBFS | -16 to -28 dBFS | B only |
| from 42.9 s | -120 dBFS | -120 dBFS (silent stream) | both paused |

**Both tabs arrive in the one Chrome capture, mixed.** There is no OS-level way to separate tabs, confirming §5: true per-tab capture needs the M7 extension. The per-app capture worked unchanged on a Bluetooth output: process loopback does not depend on the output device.

On the Bluetooth output (`Headphones (Dubstep Buzz X9)`: 20 %, -23.6 dB, not muted, **hardware volume**; read-only check), the system-mix level matched the per-app (digital) level, unlike on the Dell output, which uses software volume. See finding 4.

### Spotify / Electron

Not installed on this machine: **unverified**.

### Auto-reattach

See T3 above: it works by executable name, polled once a second. The exit is noticed within about 1 s, and in the meantime the dead target's stream simply reads as zeros.

## Result

**S2 passes.** System-mix and per-app (process-tree) loopback both work in shared mode with real-time delivery. The build check works, idle apps deliver silence, Chrome's tabs arrive mixed in one capture, and auto-reattach by executable name works. Spotify and other Electron apps were not available on this machine: **unverified**. The microphone was never opened (G2), and volume, mute and devices were never changed (G3).

## Findings

1. **System-mix loopback goes quiet in two different ways.** With nothing playing it delivers no packets at all, while per-app loopback delivers a steady stream of zeros. M1 must therefore not drive the analysis clock purely from arriving packets: a gap with no packets has to be treated as silence and still produce (silent) feature frames, or the renderer would freeze on the last frame. Design note for M1/viz-engine.
2. **"Waiting for audio from X" has to be detected from the level, not from WASAPI's silent flag**: the per-app zero stream is not flagged silent. A level gate (§6.2, -60 dBFS start) is the right test.
3. Packets arrive about every 10 ms (about 480 frames at 48 kHz).
4. **Whether the system-mix level depends on the volume slider depends on the device.** On the Dell output (software volume) loopback was taken after the master volume and before mute: at 20 % (-24.4 dB) the analysis saw the music 24 dB quieter than it is. On the Bluetooth headphones (hardware volume) loopback saw the full digital level at the same 20 %. So the same song can arrive at analysis 24 dB apart depending on the output device. AGC (§6.2) can make up gain, but the -60 dBFS noise gate would close on quiet passages on software-volume devices at low settings. Options for M2: compensate by the master volume when the device has no hardware volume (read-only, nothing is ever set, G3), or make the gate relative to the long-term level.
5. **Per-app loopback is taken before volume and mute**, so its levels are exact and independent of the volume slider. A muted output still produces a signal in both modes, so visuals will keep reacting while the user has muted the sound. Decide later whether that is wanted.
6. **The default output on this machine is the Dell monitor's audio, not the built-in speakers.** The capture follows whatever Windows has as default; §5 already requires following default-device changes (M1/M3).
