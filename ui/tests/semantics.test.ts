import { describe, expect, it } from "vitest";
import { JitterBuffer } from "../src/renderer/feature-source";
import { lowEndHit, Semantics, SEMANTICS_PARAMS } from "../src/renderer/semantics";
import type { FeatureFrame } from "../src/shared/FeatureFrame";
import { makeFrame } from "./frame-fixture";

const FPS = 60;

/** A frame of music at `seq` (at 60 frames/s) with the given bass level and drum events. */
function frame(
  seq: number,
  options: {
    bands?: number[];
    bandOnset?: number[];
    kick?: boolean;
    snare?: boolean;
    hat?: boolean;
    silent?: boolean;
  } = {},
): FeatureFrame {
  const bandOnset = options.bandOnset ?? [0, 0, 0, 0, 0, 0];
  return makeFrame({
    seq,
    t: seq / FPS,
    level: { rms: 0.1, peak: 0.2, agcGainDb: 0, silent: options.silent ?? false },
    bands: options.bands ?? [0.5, 0.5, 0.5, 0.5, 0.5, 0.5],
    bandOnset,
    onset: {
      strength: Math.max(...bandOnset),
      kick: options.kick ?? false,
      snare: options.snare ?? false,
      hat: options.hat ?? false,
    },
  });
}

/** A kick of the given strength in the bass band. */
const kick = (seq: number, strength = 1): FeatureFrame =>
  frame(seq, { kick: true, bandOnset: [strength / 2, strength, 0, 0, 0, 0] });

/** Runs `seconds` of ordinary frames at `fps`, after an optional first frame; returns the values
 * at the end. Frame `seq` counts in steps of the given rate, from 1 (0 is the first frame). */
function run(s: Semantics, fps: number, seconds: number, first?: FeatureFrame) {
  let values = first === undefined ? s.values() : s.update(0, first);
  const count = Math.round(seconds * fps);
  for (let i = 1; i <= count; i++) values = s.update(1 / fps, frame(i));
  return values;
}

describe("Semantics: silence", () => {
  it("is exactly zero before any frame, with no frame, and once silence has faded", () => {
    const s = new Semantics();
    expect(s.update(1 / FPS, null)).toEqual({ bass: 0, punch: 0, snareHit: 0, hat: 0 });

    // A loud moment with a drum hit of each kind, then two seconds of silent frames.
    s.update(
      1 / FPS,
      frame(0, {
        bands: [0.9, 0.9, 0.5, 0.5, 0.5, 0.5],
        bandOnset: [1, 1, 0, 1, 0, 1],
        kick: true,
        snare: true,
        hat: true,
      }),
    );
    expect(s.values().punch).toBeGreaterThan(0.9);
    let values = s.values();
    for (let i = 1; i <= 2 * FPS; i++) {
      values = s.update(1 / FPS, frame(i, { silent: true, bands: [0.9, 0.9, 0.9, 0.9, 0.9, 0.9] }));
    }
    expect(values).toEqual({ bass: 0, punch: 0, snareHit: 0, hat: 0 });
  });

  it("treats a lost stream (no frame) like silence", () => {
    const s = new Semantics();
    s.update(1 / FPS, kick(0));
    let values = s.values();
    for (let i = 0; i < 2 * FPS; i++) values = s.update(1 / FPS, null);
    expect(values).toEqual({ bass: 0, punch: 0, snareHit: 0, hat: 0 });
  });
});

describe("Semantics: the bass level", () => {
  // A bass band at `level`, a silent sub band and loud everything else.
  const bass = (level: number): FeatureFrame => frame(1, { bands: [0, level, 0.9, 0.9, 0.9, 0.9] });

  it("follows the louder of the sub and bass bands and ignores the rest", () => {
    const s = new Semantics();
    let v = s.values();
    for (let i = 0; i < 60; i++) v = s.update(1 / FPS, bass(0.7));
    expect(v.bass).toBeCloseTo(0.7, 2);
    const sub = new Semantics();
    for (let i = 0; i < 60; i++) {
      v = sub.update(1 / FPS, frame(i, { bands: [0.8, 0.1, 0, 0, 0, 0] }));
    }
    expect(v.bass).toBeCloseTo(0.8, 2);
  });

  it("rises with the attack time and falls with the release time", () => {
    const { bassAttackMs, bassReleaseMs } = new Semantics().params;
    const rise = new Semantics();
    // One attack time constant at 1000 Hz steps: 63% of the way to 1.
    for (let i = 0; i < bassAttackMs; i++) rise.update(0.001, bass(1));
    expect(rise.values().bass).toBeCloseTo(1 - Math.exp(-1), 2);

    const fall = new Semantics();
    for (let i = 0; i < 1000; i++) fall.update(0.001, bass(0.8));
    for (let i = 0; i < bassReleaseMs; i++) fall.update(0.001, bass(0));
    expect(fall.values().bass).toBeCloseTo(0.8 * Math.exp(-1), 2);
  });

  it("is pulled to zero by a silent frame even if its bands are not", () => {
    const s = new Semantics();
    for (let i = 0; i < 30; i++) s.update(1 / FPS, bass(0.9));
    let v = s.values();
    // 0.9 falls below the off threshold (0.002) after 0.18 s * ln(450) = 1.1 s.
    for (let i = 0; i < 2 * FPS; i++) {
      v = s.update(1 / FPS, frame(i, { silent: true, bands: [0.9, 0.9, 0, 0, 0, 0] }));
    }
    expect(v.bass).toBe(0);
  });
});

describe("Semantics: drum pulses", () => {
  it("jumps to a height set by the strength on the frame of the kick", () => {
    const { pulseMin } = new Semantics().params;
    const at = (strength: number): number =>
      new Semantics().update(1 / FPS, kick(0, strength)).punch;
    expect(at(1)).toBe(1);
    // The weakest detected hit (a strength of nearly 0) still shows at the smallest pulse.
    expect(at(0.001)).toBeCloseTo(pulseMin, 2);
    expect(at(0.5)).toBeCloseTo(pulseMin + (1 - pulseMin) * 0.5, 12);
    expect(at(2)).toBe(1);
    // No onset in the bass bands, no hit.
    expect(at(0)).toBe(0);
  });

  it("fades with its time constant", () => {
    const s = new Semantics();
    const { punchReleaseMs } = s.params;
    s.update(0, kick(0)); // a full-strength kick: height 1
    // One time constant later it is 1/e of its height.
    const v = run(s, 1000, punchReleaseMs / 1000, undefined);
    expect(v.punch).toBeCloseTo(Math.exp(-1), 3);
  });

  it("looks the same at 30, 60 and 144 frames per second", () => {
    const after = (fps: number): number => run(new Semantics(), fps, 0.3, kick(0)).punch;
    const reference = after(1000);
    for (const fps of [30, 60, 144]) expect(Math.abs(after(fps) - reference)).toBeLessThan(0.005);
  });

  it("counts a frame's events once, however many pictures it is shown in", () => {
    const s = new Semantics();
    const same = kick(5);
    const first = s.update(1 / 144, same).punch;
    let previous = first;
    for (let i = 0; i < 10; i++) {
      const next = s.update(1 / 144, same).punch;
      expect(next).toBeLessThan(previous);
      previous = next;
    }
  });

  it("starts again on the next kick, and pulses never add up past 1", () => {
    const s = new Semantics();
    s.update(0, kick(0));
    let v = run(s, FPS, 0.1);
    expect(v.punch).toBeLessThan(0.6);
    v = s.update(1 / FPS, kick(7));
    expect(v.punch).toBe(1);
    expect(s.update(0, kick(8)).punch).toBe(1);
  });

  it("takes each drum's strength from its own band", () => {
    const { pulseMin } = new Semantics().params;
    // A kick flag with a strong onset only in the treble (the analyzer never makes one): nothing
    // in the bass bands, so there is no low-end hit and no pulse.
    expect(
      new Semantics().update(0, frame(0, { kick: true, bandOnset: [0, 0, 0, 0, 0, 1] })).punch,
    ).toBe(0);
    const snare = new Semantics().update(
      0,
      frame(0, { snare: true, bandOnset: [1, 1, 0, 0.5, 1, 1] }),
    );
    expect(snare.snareHit).toBeCloseTo(pulseMin + (1 - pulseMin) * 0.5, 12);
    expect(snare.punch).toBe(0);
    const hat = new Semantics().update(
      0,
      frame(0, { hat: true, bandOnset: [1, 1, 1, 1, 1, 0.25] }),
    );
    expect(hat.hat).toBeCloseTo(pulseMin + (1 - pulseMin) * 0.25, 12);
    expect(hat.snareHit).toBe(0);
  });

  it("fades the hat faster than the kick", () => {
    const s = new Semantics();
    s.update(0, frame(0, { kick: true, hat: true, bandOnset: [1, 1, 0, 0, 0, 1] }));
    const v = run(s, FPS, 0.2);
    expect(v.hat).toBeLessThan(v.punch);
  });
});

describe("low-end hits", () => {
  const onset = (bandOnset: number[], flags: { kick?: boolean } = {}): FeatureFrame =>
    frame(0, { bandOnset, kick: flags.kick ?? false });

  it("counts a kick, and a bass onset that stands alone, but not one with higher bands", () => {
    expect(lowEndHit(onset([0.3, 0.8, 0, 0, 0, 0], { kick: true }))).toBe(0.8);
    // A bass note or 808: an onset in the bass band that the kick rule did not take.
    expect(lowEndHit(onset([0, 0.6, 0, 0, 0, 0]))).toBe(0.6);
    expect(lowEndHit(onset([0.7, 0.2, 0, 0, 0, 0]))).toBe(0.7);
    // A clap or snare splashing into the bass band: something above fired too.
    expect(lowEndHit(onset([0, 0.9, 0, 0.5, 0, 0]))).toBe(0);
    expect(lowEndHit(onset([0.9, 0.9, 0, 0, 0, 0.4]))).toBe(0);
    // The analyzer's own word wins: a kick with a snare on top is still a kick.
    expect(lowEndHit(onset([0.6, 0.6, 0, 0.5, 0.5, 0], { kick: true }))).toBe(0.6);
    expect(lowEndHit(onset([0, 0, 0.9, 0.9, 0, 0]))).toBe(0);
    expect(lowEndHit(onset([0, 0, 0, 0, 0, 0]))).toBe(0);
  });

  it("pulses on a bass note the kick rule did not take", () => {
    const s = new Semantics();
    const v = s.update(1 / FPS, frame(0, { bandOnset: [0, 0.5, 0, 0, 0, 0] }));
    expect(v.punch).toBeCloseTo(s.params.pulseMin + (1 - s.params.pulseMin) * 0.5, 12);
    expect(s.punchStarted()).toBe(true);
    // The same note with a clap on top does not.
    const clap = new Semantics();
    expect(clap.update(1 / FPS, frame(0, { bandOnset: [0, 0.5, 0, 0.6, 0.6, 0] })).punch).toBe(0);
    expect(clap.punchStarted()).toBe(false);
  });

  it("takes the two band onsets of one kick, 55 ms apart, as one hit", () => {
    const s = new Semantics();
    const first = s.update(0, frame(0, { bandOnset: [0, 0.6, 0, 0, 0, 0] }));
    expect(s.punchStarted()).toBe(true);
    // Three frames (50 ms) later the sub band fires as the kick's pitch falls: same hit.
    s.update(1 / FPS, frame(1));
    s.update(1 / FPS, frame(2));
    const second = s.update(1 / FPS, frame(3, { bandOnset: [0.9, 0, 0, 0, 0, 0] }));
    expect(s.punchStarted()).toBe(false);
    expect(second.punch).toBeLessThan(first.punch);
    // More than 100 ms after the first, a new onset is a new hit (seven frames is 117 ms; six
    // would be exactly 100 ms, which rounding can put on either side).
    s.update(1 / FPS, frame(4));
    s.update(1 / FPS, frame(5));
    s.update(1 / FPS, frame(6));
    const third = s.update(1 / FPS, frame(7, { bandOnset: [0.9, 0, 0, 0, 0, 0] }));
    expect(s.punchStarted()).toBe(true);
    expect(third.punch).toBeGreaterThan(0.9);
  });

  it("reports a pulse as started once, not every time its frame is shown", () => {
    const s = new Semantics();
    const hit = frame(5, { bandOnset: [0, 0.6, 0, 0, 0, 0] });
    s.update(1 / 144, hit);
    expect(s.punchStarted()).toBe(true);
    s.update(1 / 144, hit);
    expect(s.punchStarted()).toBe(false);
  });
});

describe("Semantics with the jitter buffer", () => {
  const options = { capacity: 64, holdMs: 15, staleMs: 250, carryMs: 100 };

  it("still pulses for a kick on a frame the page skipped", () => {
    const buffer = new JitterBuffer(options);
    for (let seq = 0; seq < 30; seq++) {
      // Page clock = engine clock + 1000 ms; frames arrive 5 ms after capture. Frame 10 is a kick.
      buffer.push(seq === 10 ? kick(seq, 0.8) : frame(seq), 1005 + (seq * 1000) / FPS);
    }
    // 0.5 ms of margin against rounding in the frame times.
    const showAt = (seq: number): number => 1005.5 + (seq * 1000) / FPS + options.holdMs;
    const s = new Semantics();
    // Frame 9, then 11: the page went past frame 10.
    expect(s.update(1 / FPS, buffer.frameAt(showAt(9))).punch).toBe(0);
    const shown = buffer.frameAt(showAt(11));
    expect(shown?.seq).toBe(11);
    expect(s.update(2 / FPS, shown).punch).toBeGreaterThan(0.6);
  });
});

describe("SEMANTICS_PARAMS", () => {
  it("has a default inside its own range for every parameter", () => {
    for (const p of SEMANTICS_PARAMS) {
      expect(p.default, p.key).toBeGreaterThanOrEqual(p.min);
      expect(p.default, p.key).toBeLessThanOrEqual(p.max);
    }
  });
});
