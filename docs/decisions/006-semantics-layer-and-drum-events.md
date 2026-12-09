# 006. The Semantics layer, and how drum events reach it

- Status: accepted
- Date: 2026-12-08

## Context

§7.1 puts a Semantics layer between the frames and the visuals, so a visual asks "how hard was the kick" and not "what is band 1". M2 gives it real input: relative band levels (AGC) and the kick, snare and hat events of the onset detector.

The events are flags on one frame. The engine already makes sure thinning from 94 to 60 frames a second does not lose them (it carries them to the next frame it sends). But the page can lose them again: the display and the engine both tick at about 60 Hz on separate clocks, so now and then the page skips a frame (a kick on it would never be seen) and, on a 144 Hz display, shows the same frame two or three times (a kick would fire two or three times).

## Decision

- `Semantics` (`ui/src/renderer/semantics.ts`) turns each shown frame into `bass` (relative bass level, smoothed with an attack and a release) and three pulses, `punch` (kick), `snareHit` and `hat`. A pulse jumps to a height between `pulseMin` and 1 on the frame of the hit, by the hit's strength in its own bands, and then fades exponentially. All use `dt`. The other values in §7.1 wait for the analysis features they come from.
- A frame's events count once: a frame whose `seq` is not the one used last time is new, so a repeated frame adds nothing, and an engine restart (which starts `seq` again) needs no special case.
- `JitterBuffer.frameAt` carries the events of frames it skipped onto the frame it returns (flags OR-ed, strengths the larger, as in the engine), up to `carryMs` back. It must be called once per picture with increasing times.
- The bass glow draws `1 - (1 - body)(1 - punch)`: a pulse lifts the glow by its share of what is left up to full. It has no envelope of its own and still goes through the SafetyLimiter (G15).
- `Visual.update` takes `(dt, timeS, semantics, frame)`: §7.1 sketches `(dt, semantics, frame)`, but the glow's wave needs the page time.

## Consequences

- A kick lands on every detected hit, at any display rate, and does not double. Checked in Vitest with a skipped frame, a repeated frame, and 30, 60 and 144 fps.
- `frameAt` is no longer a pure lookup. A second call for the same moment returns the plain frame, without the carried events.
- `TimelineSource` (plain-browser dev mode and the Playwright harness) does not carry events: the harness must step at least as fast as the frames (60 Hz), or events on skipped frames are lost.
- Moving the visual delay slider replays or skips a few frames of events around the change. Not worth special handling.
- The pulse heights and fades (`pulseMin` 0.6, 150 / 120 / 60 ms) are starting points, logged in `docs/tuning-log.md` and to be judged by ear (G11).
