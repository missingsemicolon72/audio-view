import { describe, expect, it } from "vitest";
import {
  HIT_SHOWN_GLOW,
  SILENCE_SETTLE_FRAMES,
  STEP_EPSILON_S,
  captionOf,
  heatColor,
  niceStep,
  parseFrames,
  sheetLayout,
  stepTimeMs,
  summarizeTrace,
  traceLayout,
  traceX,
  traceY,
  windowRange,
  type TraceFrame,
  type TraceRow,
} from "../src/renderer/harness-model";
import { TimelineSource } from "../src/renderer/feature-source";
import { kickTimeline } from "../src/renderer/timeline";
import { makeFrame } from "./frame-fixture";

/** The error message of a failed parse, or "" if it succeeded. */
function errorOf(parsed: ReturnType<typeof parseFrames>): string {
  return "error" in parsed ? parsed.error : "";
}

describe("parseFrames", () => {
  const frames = Array.from({ length: 5 }, (_, i) => makeFrame({ seq: i, t: i / 60 }));

  it("accepts frames in time order", () => {
    const parsed = parseFrames(frames);
    expect("frames" in parsed && parsed.frames.length).toBe(5);
  });

  it("names the first frame that is not a frame of the supported schema", () => {
    const broken = [...frames.slice(0, 3), { ...frames[3], schemaVersion: 1 }, frames[4]];
    expect(parseFrames(broken)).toEqual({
      error: "frame 3 is not a FeatureFrame of the supported schema version",
    });
    expect(errorOf(parseFrames([frames[0], "text"]))).toContain("frame 1");
    expect(parseFrames({})).toEqual({ error: "frames must be a list" });
  });

  it("refuses frames that go back in time or stand still", () => {
    const again = [frames[0], frames[1], makeFrame({ seq: 2, t: 1 / 60 })];
    expect(errorOf(parseFrames(again))).toContain("frame 2");
    const backwards = [frames[2], frames[1]];
    expect(errorOf(parseFrames(backwards))).toContain("frame 1");
  });
});

describe("stepTimeMs", () => {
  it("lands each frame of a timeline on itself, never on the one before", () => {
    const frames = kickTimeline();
    const source = new TimelineSource(frames, 100);
    for (const frame of frames) {
      expect(source.frameAt(stepTimeMs(frame))?.seq).toBe(frame.seq);
    }
    expect(stepTimeMs(makeFrame({ t: 2 }))).toBeCloseTo((2 + STEP_EPSILON_S) * 1000, 9);
  });
});

/** A row of a quiet trace; override what a test cares about. A kick is a hit unless said
 * otherwise. */
function row(t: number, overrides: Partial<TraceRow> = {}): TraceRow {
  return {
    seq: Math.round(t * 60),
    t,
    silent: false,
    kick: false,
    snare: false,
    hatEvent: false,
    bass: 0.5,
    punch: 0,
    snareHit: 0,
    hat: 0,
    body: 0,
    drive: 0,
    glow: 0,
    held: 0,
    flashes: 0,
    alpha: 0,
    ...overrides,
    hit: overrides.hit ?? overrides.kick ?? false,
  };
}

describe("summarizeTrace", () => {
  it("counts events and measures the glow on each kick and just before the next", () => {
    // Kicks at frames 10 and 40; glow jumps to 0.8 on the kick, is 0.7 on the next frame, and
    // decays to 0.05 by the frame before the next kick.
    const rows = Array.from({ length: 60 }, (_, i) => {
      const sinceKick = i < 10 ? -1 : i < 40 ? i - 10 : i - 40;
      const glow = sinceKick < 0 ? 0 : Math.max(0.05, 0.8 - 0.1 * sinceKick);
      return row(i / 60, { kick: i === 10 || i === 40, glow, alpha: glow * 0.7 });
    });
    const s = summarizeTrace(rows);
    expect(s.frames).toBe(60);
    expect(s.seconds).toBeCloseTo(59 / 60, 9);
    expect(s.events).toEqual({ kick: 2, hit: 2, snare: 0, hat: 0 });
    expect(s.hitGlow.count).toBe(2);
    expect(s.hitGlow.max).toBeCloseTo(0.8, 9);
    expect(s.hitsNotShown).toBe(0);
    expect(s.valleyGlow.count).toBe(1);
    expect(s.valleyGlow.max).toBeCloseTo(0.05, 9);
    expect(s.glowToAlpha).toBeCloseTo(1, 6);
    expect(s.idleMaxAlpha).toBe(0);
  });

  it("flags hits whose glow stayed under what a low-end pulse should reach", () => {
    const rows = [
      row(0, { kick: true, glow: HIT_SHOWN_GLOW - 0.1 }),
      row(1 / 60, { glow: HIT_SHOWN_GLOW - 0.2 }),
      row(2 / 60),
      row(0.5, { kick: true, glow: 0.9 }),
    ];
    const s = summarizeTrace(rows);
    expect(s.hitsNotShown).toBe(1);
    expect(s.hitGlow.min).toBeCloseTo(HIT_SHOWN_GLOW - 0.1, 9);
  });

  it("takes the highest of the hit's frame and the next", () => {
    const rows = [row(0, { kick: true, glow: 0.3 }), row(1 / 60, { glow: 0.9 })];
    expect(summarizeTrace(rows).hitGlow.max).toBeCloseTo(0.9, 9);
  });

  it("checks darkness only after silence has lasted long enough to settle", () => {
    const silent = (i: number, alpha: number): TraceRow => row(i / 60, { silent: true, alpha });
    const rows = [
      // Early in the silence the glow may still be fading: not counted.
      ...Array.from({ length: SILENCE_SETTLE_FRAMES }, (_, i) => silent(i, 0.3)),
      ...Array.from({ length: 10 }, (_, i) => silent(SILENCE_SETTLE_FRAMES + i, 0)),
    ];
    const s = summarizeTrace(rows);
    expect(s.settledSilentFrames).toBe(11);
    expect(s.settledSilentMaxAlpha).toBe(0.3);
    const dark = summarizeTrace(
      rows.map((r, i) => (i > SILENCE_SETTLE_FRAMES ? r : { ...r, alpha: 0 })),
    );
    expect(dark.settledSilentMaxAlpha).toBe(0);
    // A file with no long silence reports none rather than "dark".
    expect(summarizeTrace([row(0), row(1 / 60)]).settledSilentFrames).toBe(0);
  });

  it("reports alpha drawn while the glow was exactly zero", () => {
    const s = summarizeTrace([
      row(0, { glow: 0, alpha: 0.02 }),
      row(1 / 60, { glow: 0.5, alpha: 0.5 }),
    ]);
    expect(s.idleMaxAlpha).toBe(0.02);
  });

  it("reports the limiter's counters and copes with an empty run", () => {
    const s = summarizeTrace([row(0, { flashes: 1 }), row(1 / 60, { flashes: 3, held: 4 })]);
    expect(s.limiter).toEqual({ heldFrames: 4, mostFlashes: 3 });
    const empty = summarizeTrace([]);
    expect(empty.frames).toBe(0);
    expect(empty.seconds).toBe(0);
    expect(empty.glow.max).toBe(0);
  });
});

describe("trace window, time steps, colours and layout", () => {
  const timed = Array.from({ length: 10 }, (_, i) => ({ t: i / 2 })); // 0, 0.5 ... 4.5

  it("selects the rows inside a time range, with either end open", () => {
    expect(windowRange(timed, null, null)).toEqual([0, 10]);
    expect(windowRange(timed, 1, 2)).toEqual([2, 5]);
    expect(windowRange(timed, 1.2, null)).toEqual([3, 10]);
    expect(windowRange(timed, null, 0.9)).toEqual([0, 2]);
    // Nothing in range gives an empty range, which the picture answers with the whole file.
    const [start, end] = windowRange(timed, 100, 200);
    expect(end).toBeLessThanOrEqual(start);
    expect(windowRange([], 0, 1)).toEqual([0, 0]);
  });

  it("picks round time steps with about ten labels", () => {
    expect(niceStep(10)).toBe(1);
    expect(niceStep(2)).toBeCloseTo(0.2, 12);
    expect(niceStep(100)).toBe(10);
    expect(niceStep(200)).toBe(20);
    expect(niceStep(45)).toBe(5);
    expect(niceStep(0)).toBeGreaterThan(0);
  });

  it("goes from dark to bright over 0 to 1, and clamps what is outside", () => {
    const sum = (c: number[]): number => c.reduce((a, b) => a + b, 0);
    const levels = [0, 0.25, 0.5, 0.75, 1].map((v) => sum(heatColor(v)));
    expect([...levels].sort((a, b) => a - b)).toEqual(levels);
    expect(heatColor(-1)).toEqual(heatColor(0));
    expect(heatColor(7)).toEqual(heatColor(1));
    expect(heatColor(Number.NaN)).toEqual(heatColor(0));
    for (const channel of heatColor(0.6)) expect(channel).toBeGreaterThanOrEqual(0);
  });

  it("stacks the trace panels without overlap, all inside the picture", () => {
    const l = traceLayout();
    const panels = [l.spectrogram, l.bands, l.glow];
    for (const p of panels) {
      expect(p.x).toBe(panels[0]?.x);
      expect(p.x + p.w).toBeLessThanOrEqual(l.width);
      expect(p.y + p.h).toBeLessThanOrEqual(l.height);
    }
    expect(l.spectrogram.y + l.spectrogram.h).toBeLessThan(l.bands.y);
    expect(l.bands.y + l.bands.h).toBeLessThan(l.glow.y);
    // The event rows sit above the spectrogram, in order, and the time labels under the glow.
    expect(l.eventsY[0]).toBeLessThan(l.eventsY[1]);
    expect(l.eventsY[2]).toBeLessThan(l.spectrogram.y);
    expect(l.axisY).toBe(l.glow.y + l.glow.h);
    expect(l.axisY + 16).toBeLessThan(l.height);
  });
});

describe("sheet and trace geometry", () => {
  it("lays pictures out in columns with a caption under each, inside the sheet", () => {
    const layout = sheetLayout(10, 320, 180, 4);
    expect(layout.cells).toHaveLength(10);
    expect(layout.cells[0]).toEqual({ x: 6, y: 6, w: 320, h: 180 });
    expect(layout.cells[4]?.x).toBe(layout.cells[0]?.x);
    expect((layout.cells[4]?.y ?? 0) > (layout.cells[0]?.y ?? 0) + 180 + layout.captionH - 1).toBe(
      true,
    );
    for (const c of layout.cells) {
      expect(c.x + c.w).toBeLessThanOrEqual(layout.width);
      expect(c.y + c.h + layout.captionH).toBeLessThanOrEqual(layout.height);
    }
    // Pictures never overlap.
    const keys = new Set(layout.cells.map((c) => `${c.x},${c.y}`));
    expect(keys.size).toBe(10);
  });

  it("uses fewer columns for few pictures, and copes with none", () => {
    expect(sheetLayout(2, 100, 50, 4).cells.map((c) => c.x)).toEqual([6, 112]);
    expect(sheetLayout(0, 100, 50, 4).cells).toEqual([]);
  });

  it("captions a picture with its time, glow and events", () => {
    expect(captionOf(row(4.2095, { glow: 0.826 }))).toBe("4.210 s  glow 0.83");
    expect(captionOf(row(1, { glow: 0, kick: true, hatEvent: true }))).toBe(
      "1.000 s  glow 0.00  KH",
    );
  });

  it("maps time and 0-1 values into the plot, clamping values", () => {
    const frame: TraceFrame = { plot: { x: 10, y: 20, w: 100, h: 50 }, startS: 2, endS: 4 };
    expect(traceX(frame, 2)).toBe(10);
    expect(traceX(frame, 3)).toBe(60);
    expect(traceX(frame, 4)).toBe(110);
    expect(traceY(frame, 0)).toBe(70);
    expect(traceY(frame, 1)).toBe(20);
    expect(traceY(frame, 0.5)).toBe(45);
    expect(traceY(frame, 3)).toBe(20);
    expect(traceY(frame, -1)).toBe(70);
    expect(traceY(frame, Number.NaN)).toBe(70);
    // A single instant does not divide by zero.
    expect(Number.isFinite(traceX({ ...frame, startS: 1, endS: 1 }, 1))).toBe(true);
  });
});
