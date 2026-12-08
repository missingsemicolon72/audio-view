import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { FeatureFrame } from "../src/shared/FeatureFrame";
import {
  ArrivalWindow,
  isFeatureFrame,
  SUPPORTED_SCHEMA_VERSION,
} from "../src/renderer/live-frames";
import { makeFrame } from "./frame-fixture";

const frame = (seq: number): FeatureFrame => makeFrame({ seq, t: seq / 60 });

describe("isFeatureFrame", () => {
  it("accepts a frame as the shell sends it", () => {
    expect(isFeatureFrame(JSON.parse(JSON.stringify(frame(3))))).toBe(true);
  });

  it("rejects anything else", () => {
    const noLevel: Partial<FeatureFrame> = frame(0);
    delete noLevel.level;
    expect(isFeatureFrame(null)).toBe(false);
    expect(isFeatureFrame("frame")).toBe(false);
    expect(isFeatureFrame(noLevel)).toBe(false);
    expect(isFeatureFrame({ ...frame(0), t: "0" })).toBe(false);
    expect(isFeatureFrame({ ...frame(0), bands: null })).toBe(false);
    expect(isFeatureFrame({ ...frame(0), level: { rms: 0 } })).toBe(false);
  });

  it("rejects frames without the onset fields, and frames of another schema version", () => {
    const noOnset: Partial<FeatureFrame> = frame(0);
    delete noOnset.onset;
    const noBandOnset: Partial<FeatureFrame> = frame(0);
    delete noBandOnset.bandOnset;
    expect(isFeatureFrame(noOnset)).toBe(false);
    expect(isFeatureFrame(noBandOnset)).toBe(false);
    expect(isFeatureFrame({ ...frame(0), onset: { strength: 0, kick: 1 } })).toBe(false);
    expect(isFeatureFrame({ ...frame(0), level: { rms: 0, peak: 0, silent: false } })).toBe(false);
    // A frame from an older or newer shell is not drawn.
    expect(isFeatureFrame({ ...frame(0), schemaVersion: SUPPORTED_SCHEMA_VERSION - 1 })).toBe(
      false,
    );
    expect(isFeatureFrame({ ...frame(0), schemaVersion: SUPPORTED_SCHEMA_VERSION + 1 })).toBe(
      false,
    );
  });

  it("supports exactly the schema version the Rust side sends", () => {
    const rust = readFileSync(
      new URL("../../crates/viz-features/src/lib.rs", import.meta.url),
      "utf8",
    );
    const match = /pub const SCHEMA_VERSION: u32 = (\d+);/.exec(rust);
    expect(match).not.toBeNull();
    expect(Number(match?.[1])).toBe(SUPPORTED_SCHEMA_VERSION);
  });
});

describe("ArrivalWindow", () => {
  const PERIOD_MS = 1000 / 60;

  it("keeps the newest arrivals, oldest first", () => {
    const w = new ArrivalWindow(3);
    for (let seq = 0; seq < 5; seq++) w.push(seq, seq * PERIOD_MS, seq * PERIOD_MS + 7);
    expect(w.list().map((a) => a.seq)).toEqual([2, 3, 4]);
    expect(w.list()[0]).toEqual({ seq: 2, sendMs: 2 * PERIOD_MS, arrivalMs: 2 * PERIOD_MS + 7 });
  });

  it("counts gaps in the sequence as lost frames", () => {
    const w = new ArrivalWindow(10);
    for (const seq of [10, 11, 13, 14]) w.push(seq, seq * PERIOD_MS, seq * PERIOD_MS + 5);
    const s = w.summary();
    expect(s.expected).toBe(5);
    expect(s.received).toBe(4);
    expect(s.lost).toBe(1);
    expect(s.jitterMs.max).toBeCloseTo(0, 9);
  });

  it("is empty before the first frame", () => {
    const s = new ArrivalWindow(4).summary();
    expect(s.received).toBe(0);
    expect(s.lost).toBe(0);
  });
});
