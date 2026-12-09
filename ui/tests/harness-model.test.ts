import { describe, expect, it } from "vitest";
import {
  KICK_SHOWN_GLOW,
  SILENCE_SETTLE_FRAMES,
  STEP_EPSILON_S,
  captionOf,
  parseFrames,
  sheetLayout,
  stepTimeMs,
  summarizeTrace,
  traceX,
  traceY,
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

/** A row of a quiet, loud-free trace; override what a test cares about. */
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
    expect(s.events).toEqual({ kick: 2, snare: 0, hat: 0 });
    expect(s.kickGlow.count).toBe(2);
    expect(s.kickGlow.max).toBeCloseTo(0.8, 9);
    expect(s.kicksNotShown).toBe(0);
    expect(s.valleyGlow.count).toBe(1);
    expect(s.valleyGlow.max).toBeCloseTo(0.05, 9);
    expect(s.glowToAlpha).toBeCloseTo(1, 6);
    expect(s.idleMaxAlpha).toBe(0);
  });

  it("flags kicks whose glow stayed under what a kick pulse should reach", () => {
    const rows = [
      row(0, { kick: true, glow: KICK_SHOWN_GLOW - 0.1 }),
      row(1 / 60, { glow: KICK_SHOWN_GLOW - 0.2 }),
      row(2 / 60),
      row(0.5, { kick: true, glow: 0.9 }),
    ];
    const s = summarizeTrace(rows);
    expect(s.kicksNotShown).toBe(1);
    expect(s.kickGlow.min).toBeCloseTo(KICK_SHOWN_GLOW - 0.1, 9);
  });

  it("takes the highest of the kick's frame and the next", () => {
    const rows = [row(0, { kick: true, glow: 0.3 }), row(1 / 60, { glow: 0.9 })];
    expect(summarizeTrace(rows).kickGlow.max).toBeCloseTo(0.9, 9);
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
