import { describe, expect, it } from "vitest";
import { TimelineSource } from "../src/renderer/feature-source";
import { correlation, summarizeProbe } from "../src/renderer/pixel-probe";
import { Semantics, type SemanticValues } from "../src/renderer/semantics";
import { KICK_TIMELINE, kickTimeline, kickTimelineDuration } from "../src/renderer/timeline";
import { BassGlowModel } from "../src/renderer/visuals/bass-glow-model";
import type { FeatureFrame } from "../src/shared/FeatureFrame";
import { makeFrame } from "./frame-fixture";

const timeline = new TimelineSource(kickTimeline(), kickTimelineDuration());

/** Glow over the kick timeline at `fps`, as (time, glow) pairs, through Semantics and the model. */
function play(fps: number): { t: number; glow: number }[] {
  const semantics = new Semantics();
  const model = new BassGlowModel();
  const out: { t: number; glow: number }[] = [];
  const frames = Math.round(kickTimelineDuration() * fps);
  for (let i = 0; i < frames; i++) {
    const t = i / fps;
    const values = semantics.update(i === 0 ? 0 : 1 / fps, timeline.frameAtTime(t));
    out.push({ t, glow: model.update(t, values) });
  }
  return out;
}

const values = (v: Partial<SemanticValues>): SemanticValues => ({
  bass: 0,
  punch: 0,
  snareHit: 0,
  hat: 0,
  ...v,
});

describe("BassGlowModel on the kick timeline", () => {
  const k = KICK_TIMELINE;
  const at60 = play(60);
  const glowAt = (t: number): number => at60.find((s) => s.t >= t)?.glow ?? Number.NaN;

  it("draws exactly nothing in silence", () => {
    expect(at60.filter((s) => s.t < k.silenceBeforeS).every((s) => s.glow === 0)).toBe(true);
    // One second into the closing silence, the pulse and the body have faded out.
    const end = k.silenceBeforeS + k.kicksS;
    expect(at60.filter((s) => s.t > end + 1).every((s) => s.glow === 0)).toBe(true);
  });

  it("jumps up on a kick within two frames and falls back before the next", () => {
    const beat = k.silenceBeforeS + 1;
    expect(glowAt(beat + 2 / 60)).toBeGreaterThan(0.6);
    expect(glowAt(beat + 0.45)).toBeLessThan(0.3);
  });

  it("looks the same at 30 and 60 fps", () => {
    const at30 = play(30);
    const glow30 = (t: number): number => at30.find((s) => s.t >= t - 1e-9)?.glow ?? Number.NaN;
    for (let beat = 0; beat < 7; beat++) {
      const mid = k.silenceBeforeS + beat * 0.5 + 0.2;
      expect(Math.abs(glow30(mid) - glowAt(mid))).toBeLessThan(0.05);
    }
    const mean = (list: { glow: number }[]): number =>
      list.reduce((s, x) => s + x.glow, 0) / list.length;
    expect(Math.abs(mean(at30) - mean(at60))).toBeLessThan(0.05);
  });

  it("is not held back by the safety limiter at 120 BPM", () => {
    const semantics = new Semantics();
    const model = new BassGlowModel();
    for (let i = 0; i < kickTimelineDuration() * 60; i++) {
      model.update(i / 60, semantics.update(1 / 60, timeline.frameAtTime(i / 60)));
    }
    expect(model.status().held).toBe(0);
  });
});

describe("BassGlowModel mixing", () => {
  const model = (): BassGlowModel => new BassGlowModel();

  it("is dark for a bass at its usual level and lit only by louder bass", () => {
    expect(model().update(0, values({ bass: 0.5 }))).toBe(0);
    expect(model().update(0, values({ bass: 0.2 }))).toBe(0);
    // Halfway from the floor (0.5) to the ceiling (1) is half of the body glow (0.2).
    expect(model().update(0, values({ bass: 0.75 }))).toBeCloseTo(0.1, 12);
    expect(model().update(0, values({ bass: 1 }))).toBeCloseTo(0.2, 12);
  });

  it("shows a kick pulse by itself at its full height", () => {
    expect(model().update(0, values({ punch: 0.8 }))).toBeCloseTo(0.8, 12);
  });

  it("lifts the glow by the pulse's share of what is left, and never past 1", () => {
    // Body 0.1, pulse 0.6: 1 - 0.9 * 0.4.
    expect(model().update(0, values({ bass: 0.75, punch: 0.6 }))).toBeCloseTo(0.64, 12);
    expect(model().update(0, values({ bass: 1, punch: 1 }))).toBe(1);
  });

  it("does not let loud bass pin the glow: a hit still stands out from it", () => {
    const m = model();
    const loud = m.update(0, values({ bass: 1 }));
    const hit = m.update(1, values({ bass: 1, punch: 0.8 }));
    expect(loud).toBeCloseTo(0.2, 12);
    expect(hit - loud).toBeGreaterThan(0.3);
  });

  it("ignores snares and hats (this visual is about the bass)", () => {
    expect(model().update(0, values({ snareHit: 1, hat: 1 }))).toBe(0);
  });

  it("copes with a range set backwards or to nothing", () => {
    const m = new BassGlowModel({ ...model().params, bodyFloor: 0.9, bodyCeiling: 0.1 });
    const glow = m.update(0, values({ bass: 1 }));
    expect(Number.isFinite(glow)).toBe(true);
    expect(glow).toBeGreaterThanOrEqual(0);
    expect(glow).toBeLessThanOrEqual(1);
  });
});

/** A frame like the analyzer makes of a dense bass note with a kick on every beat (measured on
 * the synthetic `dense-bass` scene, viz-cli): bass hovers at its usual level, a kick lifts it
 * only to about 0.7 and with a weak onset (0.4), and it dips under 0.4 right after. */
function denseBassFrame(i: number, kickEveryFrames: number): FeatureFrame {
  const sinceKick = i % kickEveryFrames;
  const wobble = 0.03 * Math.sin(i * 2.3);
  const bass = sinceKick === 0 ? 0.7 : sinceKick < 4 ? 0.4 : 0.5 + wobble;
  const isKick = sinceKick === 0;
  return makeFrame({
    seq: i,
    t: i / 60,
    level: { rms: 0.1, peak: 0.3, agcGainDb: -9, silent: false },
    bands: [bass - 0.05, bass, 0.5, 0.5, 0.5, 0.5],
    bandOnset: [0, isKick ? 0.4 : 0, 0, 0, 0, 0],
    onset: { strength: isKick ? 0.4 : 0, kick: isKick, snare: false, hat: false },
  });
}

describe("BassGlowModel on a dense mix", () => {
  it("pulses on every kick, and falls to dark between them", () => {
    const semantics = new Semantics();
    const model = new BassGlowModel();
    const everyFrames = 30; // 120 BPM
    const peaks: number[] = [];
    const valleys: number[] = [];
    for (let i = 0; i < 8 * 60; i++) {
      const glow = model.update(i / 60, semantics.update(1 / 60, denseBassFrame(i, everyFrames)));
      if (i < 2 * 60) continue; // let the first beats settle
      if (i % everyFrames === 0) peaks.push(glow);
      if (i % everyFrames === everyFrames - 1) valleys.push(glow);
    }
    // The weakest detected kick still shows clearly: the smallest pulse is 0.6.
    expect(Math.min(...peaks)).toBeGreaterThan(0.6);
    // And the glow is nearly gone just before the next one, so the pulses read as pulses.
    expect(Math.max(...valleys)).toBeLessThan(0.1);
    expect(model.status().held).toBe(0);
  });
});

describe("BassGlowModel and the safety limiter", () => {
  it("holds back kicks that would flash more than three times a second", () => {
    const semantics = new Semantics();
    const model = new BassGlowModel();
    let mostFlashes = 0;
    // A kick every 7 frames is 8.6 a second.
    for (let i = 0; i < 6 * 60; i++) {
      model.update(i / 60, semantics.update(1 / 60, denseBassFrame(i, 7)));
      mostFlashes = Math.max(mostFlashes, model.status().flashes ?? 0);
    }
    expect(model.status().held).toBeGreaterThan(0);
    expect(mostFlashes).toBeLessThanOrEqual(3);
  });
});

describe("BassGlowModel with the flash limiter off (dev test only)", () => {
  /** The glow the model draws for a kick every 7 frames (8.6 a second), and what it asked for. */
  function fastKicks(enforce: boolean) {
    const semantics = new Semantics();
    const model = new BassGlowModel(undefined, undefined, enforce);
    const drawn: number[] = [];
    const asked: number[] = [];
    for (let i = 0; i < 6 * 60; i++) {
      drawn.push(model.update(i / 60, semantics.update(1 / 60, denseBassFrame(i, 7))));
      asked.push(model.status().drive ?? 0);
    }
    return { model, drawn, asked };
  }

  it("is on by default, and says so in its status", () => {
    expect(new BassGlowModel().status().limiter).toBe(1);
    expect(fastKicks(true).model.status().limiter).toBe(1);
    // With it on the limiter changes the glow at this speed.
    const on = fastKicks(true);
    expect(on.drawn.some((g, i) => g !== on.asked[i])).toBe(true);
  });

  it("draws exactly what was asked for, and still counts what the limiter would have held", () => {
    const off = fastKicks(false);
    expect(off.drawn).toEqual(off.asked);
    expect(off.model.status().limiter).toBe(0);
    expect(off.model.status().held).toBeGreaterThan(0);
    // The same input, limited: the same count of held frames, since the limiter's own
    // bookkeeping does not depend on whether its output is used.
    expect(off.model.status().held).toBe(fastKicks(true).model.status().held);
  });

  it("changes nothing at a pace the limiter does not touch", () => {
    const run = (enforce: boolean): number[] => {
      const semantics = new Semantics();
      const model = new BassGlowModel(undefined, undefined, enforce);
      return Array.from({ length: 4 * 60 }, (_, i) =>
        model.update(i / 60, semantics.update(1 / 60, denseBassFrame(i, 30))),
      );
    };
    expect(run(false)).toEqual(run(true));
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
