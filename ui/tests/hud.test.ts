import { describe, expect, it } from "vitest";
import type { FeatureFrame } from "../src/shared/FeatureFrame";
import { JitterBuffer } from "../src/renderer/feature-source";
import { drawHud, type PlotContext } from "../src/renderer/hud";
import {
  barRects,
  calibrationLine,
  delayLine,
  eventsLine,
  formatDbfs,
  hudLayout,
  levelLine,
  meterFraction,
  semanticsLine,
  truncate,
} from "../src/renderer/hud-model";
import { SnapshotPlan } from "../src/renderer/snapshot";
import { makeFrame } from "./frame-fixture";

function frame(overrides: Partial<FeatureFrame> = {}): FeatureFrame {
  return makeFrame({
    level: { rms: 0.1, peak: 0.5, agcGainDb: 0, silent: false },
    bands: [0.1, 0.2, 0.4, 0.6, 0.8, 1],
    spectrum: Array.from({ length: 64 }, (_, i) => i / 63),
    ...overrides,
  });
}

interface Call {
  op: "fillRect" | "fillText" | "clearRect";
  args: (string | number)[];
  fill: string;
}

/** A 2D context that only records what is drawn. */
function recorder(): { ctx: PlotContext; calls: Call[] } {
  const calls: Call[] = [];
  const fill = (): string => (typeof ctx.fillStyle === "string" ? ctx.fillStyle : "");
  const ctx: PlotContext = {
    fillStyle: "",
    font: "",
    textAlign: "left",
    textBaseline: "alphabetic",
    clearRect: (...args) => calls.push({ op: "clearRect", args, fill: fill() }),
    fillRect: (...args) => calls.push({ op: "fillRect", args, fill: fill() }),
    fillText: (...args) => calls.push({ op: "fillText", args, fill: fill() }),
  };
  return { ctx, calls };
}

describe("hud layout and bars", () => {
  it("fits its text, meter, bars and labels inside the canvas", () => {
    const layout = hudLayout(10);
    expect(layout.lineY).toHaveLength(10);
    for (const area of [layout.meter, layout.bands, layout.spectrum]) {
      expect(area.x).toBeGreaterThanOrEqual(0);
      expect(area.x + area.w).toBeLessThanOrEqual(layout.width);
      expect(area.y + area.h).toBeLessThanOrEqual(layout.height);
    }
    expect(layout.bands.x + layout.bands.w).toBeLessThan(layout.spectrum.x);
    expect(layout.lineY.at(-1) ?? 0).toBeLessThan(layout.meter.y);
    expect(hudLayout(11).height).toBeGreaterThan(layout.height);
  });

  it("grows each bar from the bottom in proportion to its value, clamped to 0-1", () => {
    const area = { x: 10, y: 20, w: 60, h: 100 };
    const bars = barRects([0, 0.5, 1, 2, -1, Number.NaN], area, 0.2);
    expect(bars.map((b) => b.h)).toEqual([0, 50, 100, 100, 0, 0]);
    for (const b of bars) expect(b.y + b.h).toBe(120);
    expect(bars[0]?.x).toBeCloseTo(10 + 0.1 * 10, 12);
    expect(bars[1]?.w).toBeCloseTo(8, 12);
    expect(bars[5]?.x ?? 0).toBeLessThan(70);
  });

  it("maps level to the meter between -70 and -10 dBFS", () => {
    expect(meterFraction(0)).toBe(0);
    expect(meterFraction(10 ** (-80 / 20))).toBe(0);
    expect(meterFraction(10 ** (-40 / 20))).toBeCloseTo(0.5, 12);
    expect(meterFraction(10 ** (-10 / 20))).toBeCloseTo(1, 12);
    expect(meterFraction(1)).toBe(1);
  });
});

describe("hud text", () => {
  it("shows level and the silent flag", () => {
    expect(levelLine(null)).toBe("level: no frame");
    expect(levelLine(frame({ level: { rms: 0.1, peak: 0.5, agcGainDb: 0, silent: false } }))).toBe(
      "level: rms -20.0 | peak -6.0 dBFS | signal",
    );
    expect(levelLine(frame({ level: { rms: 0, peak: 0, agcGainDb: 0, silent: true } }))).toBe(
      "level: rms -inf | peak -inf dBFS | SILENT",
    );
    expect(formatDbfs(1)).toBe("0.0");
  });

  it("shows the delays, or that they do not apply", () => {
    expect(delayLine({ visualMs: 120, holdMs: 15, ageMs: 134.6 })).toBe(
      "delay: visual 120 ms + hold 15 ms | frame age 135 ms",
    );
    expect(delayLine({ visualMs: 0, holdMs: 15, ageMs: null })).toContain("frame age - ms");
    expect(delayLine({ visualMs: null, holdMs: null, ageMs: null })).toContain("timeline");
  });

  it("counts the drum events that have arrived", () => {
    expect(eventsLine({ kick: 12, snare: 3, hat: 40 })).toBe("events: kick 12 | snare 3 | hat 40");
  });

  it("shows what the Semantics layer hands to the visuals", () => {
    expect(semanticsLine({ bass: 0.5, punch: 0.834, snareHit: 0, hat: 1 })).toBe(
      "feel: bass 0.50 | punch 0.83 | snare 0.00 | hat 1.00",
    );
  });

  it("says clearly when the audible calibration is on", () => {
    expect(calibrationLine({ periodS: 1, amplitude: 0.08 })).toBe(
      "CALIBRATING: thump every 1 s (peak 0.08)",
    );
  });

  it("cuts long lines with an ellipsis", () => {
    expect(truncate("short")).toBe("short");
    const cut = truncate("x".repeat(100), 10);
    expect(cut).toHaveLength(10);
    expect(cut.endsWith("…")).toBe(true);
  });
});

describe("drawHud", () => {
  const lines = ["one", "two", "three"];

  it("draws one text line each, then six band bars and 64 spectrum bars", () => {
    const { ctx, calls } = recorder();
    drawHud(ctx, { lines, frame: frame() });
    const layout = hudLayout(lines.length);
    expect(calls[0]?.op).toBe("clearRect");
    expect(calls.filter((c) => c.op === "fillText").map((c) => c.args[0])).toEqual(
      expect.arrayContaining(lines),
    );
    const inside = (c: Call, area: { x: number; y: number; w: number; h: number }): boolean =>
      c.op === "fillRect" &&
      Number(c.args[0]) >= area.x - 1e-9 &&
      Number(c.args[0]) + Number(c.args[2]) <= area.x + area.w + 1e-9 &&
      Number(c.args[1]) >= area.y - 1e-9 &&
      Number(c.args[1]) + Number(c.args[3]) <= area.y + area.h + 1e-9 &&
      Number(c.args[3]) > 1;
    // bar heights are the values times the plot height; the 1 px baseline is excluded by > 1
    const bands = calls.filter((c) => inside(c, layout.bands));
    expect(bands.map((c) => c.args[3])).toEqual(
      [0.1, 0.2, 0.4, 0.6, 0.8, 1].map((v) => v * layout.bands.h),
    );
    const bins = calls.filter((c) => inside(c, layout.spectrum));
    expect(bins).toHaveLength(63); // bin 0 has height 0 and is skipped
  });

  it("fills the level meter for a signal and marks SILENT otherwise", () => {
    const layout = hudLayout(lines.length);
    const loud = recorder();
    drawHud(loud.ctx, { lines, frame: frame() });
    const fill = loud.calls.find((c) => c.op === "fillRect" && c.fill === "#4ade80");
    expect(fill?.args[2]).toBeCloseTo(layout.meter.w * meterFraction(0.1), 9);
    expect(loud.calls.some((c) => c.op === "fillText" && c.args[0] === "SILENT")).toBe(false);

    const quiet = recorder();
    drawHud(quiet.ctx, {
      lines,
      frame: frame({
        level: { rms: 0, peak: 0, agcGainDb: 0, silent: true },
        bands: [0, 0, 0, 0, 0, 0],
      }),
    });
    expect(quiet.calls.some((c) => c.op === "fillRect" && c.fill === "#4ade80")).toBe(false);
    expect(quiet.calls.some((c) => c.op === "fillText" && c.args[0] === "SILENT")).toBe(true);
  });

  it("copes with no frame at all", () => {
    const { ctx, calls } = recorder();
    drawHud(ctx, { lines, frame: null });
    expect(calls.some((c) => c.op === "fillText" && c.args[0] === "NO FRAME")).toBe(true);
  });
});

describe("SnapshotPlan", () => {
  it("takes each picture once: peak, then mid-fade, then dark", () => {
    const plan = new SnapshotPlan();
    const seen = [0, 0.3, 0.5, 0.85, 0.9, 0.6, 0.4, 0.35, 0.1, 0, 0].map((g) => plan.observe(g));
    expect(seen).toEqual([null, null, null, "peak", null, null, "mid", null, null, "dark", null]);
  });
});

describe("JitterBuffer.ageMs", () => {
  it("measures how long ago the engine captured a frame, on the page clock", () => {
    const b = new JitterBuffer({ capacity: 8, holdMs: 15, staleMs: 250, carryMs: 100 });
    const f = frame({ t: 2 });
    expect(b.ageMs(f, 5000)).toBeNull();
    b.push(f, 2007); // delivered 7 ms after capture: the fastest delivery
    // On the page clock the frame was captured at 2007 ms (the offset is taken from the
    // fastest delivery), so at 2100 ms it is 93 ms old.
    expect(b.ageMs(f, 2100)).toBeCloseTo(93, 9);
    expect(b.ageMs(f, 2007)).toBeCloseTo(0, 9);
  });
});
