import { describe, expect, it } from "vitest";
import { summarizeIpc, type IpcArrival } from "../src/renderer/ipc-stats";

const PERIOD_MS = 1000 / 60;

/** A perfect stream: frame n sent at n * period and arriving `delay` ms later. */
function stream(count: number, delay: (seq: number) => number = () => 5): IpcArrival[] {
  return Array.from({ length: count }, (_, seq) => ({
    seq,
    sendMs: seq * PERIOD_MS,
    arrivalMs: seq * PERIOD_MS + delay(seq),
  }));
}

describe("summarizeIpc", () => {
  it("reports zero jitter and no loss for a perfect stream", () => {
    const s = summarizeIpc(stream(60), 60);
    expect(s.received).toBe(60);
    expect(s.lost).toBe(0);
    expect(s.outOfOrder).toBe(0);
    expect(s.duplicates).toBe(0);
    expect(s.jitterMs.max).toBeCloseTo(0, 9);
    expect(s.latencyAboveBestMs.max).toBeCloseTo(0, 9);
    expect(s.arrivalIntervalMs.mean).toBeCloseTo(PERIOD_MS, 6);
    expect(s.sendIntervalMs.mean).toBeCloseTo(PERIOD_MS, 6);
  });

  it("measures one late frame as jitter on both sides of it", () => {
    const s = summarizeIpc(
      stream(10, (seq) => (seq === 5 ? 15 : 5)),
      10,
    );
    expect(s.jitterMs.max).toBeCloseTo(10, 9);
    expect(s.latencyAboveBestMs.max).toBeCloseTo(10, 9);
    // 9 neighbour pairs; two of them touch the late frame.
    expect(s.jitterMs.p50).toBeCloseTo(0, 9);
  });

  it("does not read a lost frame as jitter", () => {
    const arrivals = stream(10).filter((a) => a.seq !== 4);
    const s = summarizeIpc(arrivals, 10);
    expect(s.lost).toBe(1);
    expect(s.received).toBe(9);
    expect(s.jitterMs.max).toBeCloseTo(0, 9);
    expect(s.arrivalIntervalMs.max).toBeCloseTo(2 * PERIOD_MS, 6);
  });

  it("counts duplicates and out-of-order arrivals", () => {
    const a = stream(5);
    const shuffled = [a[0], a[2], a[1], a[3], a[3], a[4]].filter(
      (x): x is IpcArrival => x !== undefined,
    );
    const s = summarizeIpc(shuffled, 5);
    expect(s.outOfOrder).toBe(1);
    expect(s.duplicates).toBe(1);
    expect(s.received).toBe(5);
  });

  it("handles an empty run", () => {
    const s = summarizeIpc([], 60);
    expect(s.received).toBe(0);
    expect(s.lost).toBe(60);
    expect(s.jitterMs.max).toBe(0);
  });
});
