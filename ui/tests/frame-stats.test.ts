import { describe, expect, it } from "vitest";
import {
  distribution,
  FrameStats,
  HISTORY_FRAMES,
  MISSED_FRAME_MS,
  percentile,
} from "../src/renderer/frame-stats";

const oneToHundred = Array.from({ length: 100 }, (_, i) => i + 1);

describe("percentile", () => {
  it("uses nearest-rank on an ascending list", () => {
    expect(percentile(oneToHundred, 50)).toBe(50);
    expect(percentile(oneToHundred, 95)).toBe(95);
    expect(percentile(oneToHundred, 99)).toBe(99);
    expect(percentile(oneToHundred, 100)).toBe(100);
  });

  it("handles the edges", () => {
    expect(percentile([], 95)).toBe(0);
    expect(percentile([7], 0)).toBe(7);
    expect(percentile([7], 100)).toBe(7);
    expect(percentile([1, 2, 3], 0)).toBe(1);
  });
});

describe("distribution", () => {
  it("summarises 1..100", () => {
    expect(distribution(oneToHundred)).toEqual({ mean: 50.5, p50: 50, p95: 95, p99: 99, max: 100 });
  });

  it("does not depend on input order and does not modify the input", () => {
    const shuffled = [30, 10, 20];
    expect(distribution(shuffled).p50).toBe(20);
    expect(shuffled).toEqual([30, 10, 20]);
  });

  it("returns zeros for no data", () => {
    expect(distribution([])).toEqual({ mean: 0, p50: 0, p95: 0, p99: 0, max: 0 });
  });
});

describe("FrameStats", () => {
  it("reports fps, missed frames and both distributions", () => {
    const stats = new FrameStats();
    for (let i = 0; i < 59; i++) stats.record(1000 / 60, 0.5);
    stats.record(MISSED_FRAME_MS + 10, 2);
    const s = stats.summary();
    expect(s.frames).toBe(60);
    expect(s.missedFrames).toBe(1);
    expect(s.intervalMs.max).toBe(MISSED_FRAME_MS + 10);
    expect(s.jsMs.max).toBe(2);
    expect(s.fps).toBeGreaterThan(50);
    expect(s.fps).toBeLessThan(60);
  });

  it("keeps only the most recent frames but counts them all", () => {
    const stats = new FrameStats();
    for (let i = 0; i < HISTORY_FRAMES + 10; i++) stats.record(100, 0);
    for (let i = 0; i < HISTORY_FRAMES; i++) stats.record(10, 0);
    const s = stats.summary();
    expect(s.frames).toBe(2 * HISTORY_FRAMES + 10);
    expect(s.intervalMs.max).toBe(10);
  });

  it("is all zeros before any frame", () => {
    const s = new FrameStats().summary();
    expect(s.frames).toBe(0);
    expect(s.fps).toBe(0);
    expect(s.missedFrames).toBe(0);
  });
});
