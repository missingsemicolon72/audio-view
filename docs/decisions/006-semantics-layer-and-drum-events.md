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

## Update 2026-12-14: `punch` follows low-end hits, not only kicks

The first listening run (Laung Gawacha, docs/listening-tests.md) gave inconsistent flashes: wrong counts, hits missed, flashes on bass notes. Analysing the same track offline (`viz-cli analyze` on the mp3, then the frame harness) showed why. The track has a regular bass hit every 0.3 s or so, but the kick rule (an onset in the bass bands with a steep spectral tilt, tuned on synthetic drums) called only 191 kicks, none at all in 60 to 73 s, while the bass bands fired 782 onsets; 451 of the 591 that were not kicks were bass-only (no onset in any higher band) and as strong as the kicks. The glow followed those hits only through the slow body swell, as ragged sawteeth.

- `punch` now starts on a **low-end hit** (`lowEndHit` in `semantics.ts`): an onset in the sub or bass band that is a kick, or stands alone with no onset in a higher band. That takes in kicks, bass notes and 808s, and leaves out claps and snares that splash into the bass band. A dead time of 100 ms (`punchRefractoryMs`) makes the two band onsets of one kick (about 55 ms apart) one hit.
- The body swell now tops out at 0.2 glow (`bodyWeight`, was 0.5): the pulses carry the hits, and a big body made the safety limiter hold more.
- `snareHit` and `hat` still follow the analyzer's `snare` and `hat` events.

On that track the glow now starts 492 pulses (was 190) and 361 of them reach 0.6 or more (was 160). About a quarter still do not: the track has up to 4 hits a second and the SafetyLimiter (at most 3 flashes a second) holds the glow flat when its budget is spent. That is by design (ADR 004). Making the dropouts musical, by showing the strongest hits and softening the rest, needs the beat (M4); a limiter judged on measured luminance is M5 (docs/ideas.md).
