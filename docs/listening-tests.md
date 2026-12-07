# Listening tests

The owner is the ears (CLAUDE.md §2, §11). Claude cannot hear, so every change that affects how visuals respond to audio ends with a checkpoint of at most 5 lines, and the result is logged here.

## Track list

Real tracks live in the gitignored `local-corpus/`. Never commit audio (G6). Record only titles and what to listen for here.

| # | Track (title / artist) | Genre | What to listen for |
|---|---|---|---|
| 1 | Laung Gawacha / Nucleya | Bass-heavy electronic | Treble build-up into an already loud bass drop. Shows whether the glow still follows the kicks when the music is loud, and (M6) whether the drop reads as bigger than the build-up. |

## M1 checkpoint (2026-12-07)

Change under test: the whole M1 slice, system mix to FeatureFrames to the bass glow, with the HUD and the visual-delay slider. Run: `audioview.exe --auto-exit-seconds 180 --stats-file out/m1-t8.json` (full-screen overlay plus the control window).

1. Play a track with a clear kick, and pause it at least once. Does the glow at the bottom edge land on the kicks? (late / early / twitchy / flat / too much)
2. When you pause, does the glow fade out to nothing within about a second, and stay fully dark?
3. On Bluetooth earphones, drag the slider in "AudioView controls" until the glow lines up with what you hear. Which value (ms) looks in sync, and does it feel live as you drag?
4. Any flashing that feels too much? (The limiter allows at most 3 per second.)
5. Do Ctrl+Alt+Shift+H (HUD) and closing the controls window (quits the app) work?

Known before listening: there is no automatic level adjustment until M2, so on the speakers at volume 20 the music reaches the shader at about 0.25 to 0.5 of full scale and the glow will look weak. The earphones (hardware volume) reach about 0.6 to 0.85. Judge timing on both, brightness mainly on the earphones.

## Results log

| Date | Change under test | Tracks played | Verdict (late / early / twitchy / flat / too much flashing / good) | Notes |
|---|---|---|---|---|
| 2026-12-07 | M1 slice (bass glow, HUD, slider), 180 s run on speakers, then Bluetooth earphones (the shell saw one output-device change) | Several; last was Laung Gawacha / Nucleya | **Good on kicks. Flat on loud music. No flashing trouble.** | (1) The glow lands on kicks. But when bass or treble is mixed into the rest of the music, it does not register separately the way it is heard; it only shows up clearly when it plays alone in a quiet passage. (2) Glow fades out well within a second: fine. (3) Slider not tried: the owner did not know about it before the run. (4) No flashing that felt too much. (5) Hotkeys and closing the controls window not tried. On the earphones with loud music (Nucleya: treble build-up into an amplified bass drop) the glow is pinned at maximum and stops following the kicks; the run report agrees (glow 1.0, bass input 1.0, limiter held 68 frames). Cause: band levels are absolute (no AGC until M2) and the glow range tops out at 0.75. |
| 2026-12-07 | Calibration click track (`--calibrate`, thump once a second, peak 0.08) with the visual-delay slider, 90 s run on the Bluetooth earphones at volume 14 | Synthetic thump (no music) | **Calibration worked: sync between 200 and 250 ms.** | The owner is confident the sound and the glow match somewhere between 200 and 250 ms inclusive, and cannot narrow it by feel; a more focused test and mindset might. The thump was audible but slightly low at volume 14, so the volume went back to 20, which the owner finds fine for any sound or music. The owner did not watch whether every glow fired (busy calibrating) but believes they all did, with the thump. The calibration moved "unable to calibrate" to "between 200 and 250 ms"; the owner thinks it could be a helpful feature for Bluetooth or any delay calibration. Run report: 77 slider moves, final 200 ms, shown frames 222 ms old at 200 ms (setting plus about 22 ms), no dropped frames, no capture or click-track errors. |
| 2026-12-07 | M1 slice again (two more 180 s runs on the Bluetooth earphones, slider and hotkeys), then a 6 s run for closing the controls window | Several | **Slider: 250 ms felt right "where it matters". Hotkeys and window close work. Dense mixes still flat.** | The slider's effect was hard to see in steady music; it was noticeable going from silence to playback, when the earphones play the sound later than the capture point (Bluetooth). The owner cannot tell a real effect from placebo by feel and asked for a reliable way to judge it (see the delay discussion in the M1 report). Report numbers: the shown frame's age was the setting plus about 24 ms at every value (165 -> 189, 255 -> 280, 500 -> 523 ms), so the software shifts the picture exactly. HUD hotkey (Ctrl+Alt+Shift+H) and quit hotkey (Ctrl+Alt+Shift+Q) worked in both runs. Closing the controls window quit the app (6 s run, log line `control window closed: quitting`). The bottom glow is still flat when the mix is dense and the bass is not separable: an M2 issue (per-band AGC and onset detection). |
