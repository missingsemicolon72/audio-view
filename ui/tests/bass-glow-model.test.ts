import { describe, expect, it } from "vitest";
import { TimelineSource } from "../src/renderer/feature-source";
import { correlation, summarizeProbe } from "../src/renderer/pixel-probe";
import { KICK_TIMELINE, kickTimeline, kickTimelineDuration } from "../src/renderer/timeline";
import { BassGlowModel } from "../src/renderer/visuals/bass-glow-model";

const timeline = new TimelineSource(kickTimeline(), kickTimelineDuration());

/** Glow over the kick timeline at `fps`, as (time, glow) pairs. */
function play(fps: number): { t: number; glow: number }[] {
  const model = new BassGlowModel();
  const out: { t: number; glow: number }[] = [];
  const frames = Math.round(kickTimelineDuration() * fps);
  for (let i = 0; i < frames; i++) {
    const t = i / fps;
    out.push({ t, glow: model.update(i === 0 ? 0 : 1 / fps, t, timeline.frameAtTime(t)) });
  }
  return out;
}

describe("BassGlowModel", () => {
  const k = KICK_TIMELINE;
  const at60 = play(60);
  const glowAt = (t: number): number => at60.find((s) => s.t >= t)?.glow ?? Number.NaN;

  it("draws exactly nothing in silence", () => {
    expect(at60.filter((s) => s.t < k.silenceBeforeS).every((s) => s.glow === 0)).toBe(true);
    // One second into the closing silence, the release has finished.
    const end = k.silenceBeforeS + k.kicksS;
    expect(at60.filter((s) => s.t > end + 1).every((s) => s.glow === 0)).toBe(true);
  });

  it("jumps up on a kick within two frames and falls back before the next", () => {
    const beat = k.silenceBeforeS + 1;
    // On the relative scale (floor 0.5) the synthetic kick drops under the floor after about
    // 80 ms, so the glow peaks a little lower than it did on the old absolute scale.
    expect(glowAt(beat + 2 / 60)).toBeGreaterThan(0.6);
    expect(glowAt(beat + 0.45)).toBeLessThan(0.3);
  });

  it("looks the same at 30 and 60 fps", () => {
    // Right at a kick the two differ by sampling alone (a 30 fps step applies the new input
    // for 33 ms instead of 17), so compare the decay between beats and the average.
    const at30 = play(30);
    const glow30 = (t: number): number => at30.find((s) => s.t >= t - 1e-9)?.glow ?? Number.NaN;
    for (let beat = 0; beat < 7; beat++) {
      const mid = k.silenceBeforeS + beat * 0.5 + 0.2;
      expect(Math.abs(glow30(mid) - glowAt(mid))).toBeLessThan(0.05);
    }
    const mean = (list: { glow: number }[]): number =>
      list.reduce((s, x) => s + x.glow, 0) / list.length;
    // The pulses are short on the relative scale, so 30 fps samples them a little more coarsely.
    expect(Math.abs(mean(at30) - mean(at60))).toBeLessThan(0.05);
  });

  it("is not held back by the safety limiter at 120 BPM", () => {
    const model = new BassGlowModel();
    for (let i = 0; i < kickTimelineDuration() * 60; i++) {
      model.update(1 / 60, i / 60, timeline.frameAtTime(i / 60));
    }
    expect(model.status().held).toBe(0);
  });
});

describe("pixel probe statistics", () => {
  it("computes Pearson correlation", () => {
    expect(correlation([1, 2, 3], [2, 4, 6])).toBeCloseTo(1, 12);
    expect(correlation([1, 2, 3], [3, 2, 1])).toBeCloseTo(-1, 12);
    expect(correlation([1, 1, 1], [1, 2, 3])).toBe(0);
  });

  it("splits idle from active samples", () => {
    const s = summarizeProbe([
      { timeS: 0, drive: 0, glow: 0, meanAlpha: 0, maxAlpha: 0 },
      { timeS: 1, drive: 1, glow: 0.8, meanAlpha: 0.2, maxAlpha: 0.6 },
      { timeS: 2, drive: 0.5, glow: 0.4, meanAlpha: 0.1, maxAlpha: 0.3 },
    ]);
    expect(s.idle).toEqual({ samples: 1, maxAlpha: 0 });
    expect(s.active.samples).toBe(2);
    expect(s.active.meanAlpha).toBeCloseTo(0.15, 12);
    expect(s.correlation.glowToAlpha).toBeCloseTo(1, 12);
  });
});
