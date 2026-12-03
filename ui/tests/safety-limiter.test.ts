import { describe, expect, it } from "vitest";
import { follow } from "../src/renderer/envelope";
import { DEFAULT_SAFETY_LIMITER, SafetyLimiter } from "../src/renderer/safety-limiter";

const FPS = 60;
const DELTA = DEFAULT_SAFETY_LIMITER.flashDelta;

/** Runs `signal` (time in seconds to 0-1) through a fresh limiter at 60 fps. */
function run(signal: (t: number) => number, seconds: number): { t: number; v: number }[] {
  const limiter = new SafetyLimiter();
  return Array.from({ length: seconds * FPS }, (_, i) => {
    const t = i / FPS;
    return { t, v: limiter.limit(t, signal(t)) };
  });
}

/**
 * Independent flash count: times of opposing changes of at least DELTA, found by walking the
 * output with hysteresis, then the most flashes (pairs of changes) in any one-second window.
 */
function maxFlashesPerSecond(out: { t: number; v: number }[]): number {
  const changes: number[] = [];
  let extreme = 0;
  let rising = false;
  for (const { t, v } of out) {
    if (rising ? v >= extreme : v <= extreme) {
      extreme = v;
    } else if (Math.abs(v - extreme) >= DELTA) {
      changes.push(t);
      rising = !rising;
      extreme = v;
    }
  }
  let worst = 0;
  for (const start of changes) {
    const inWindow = changes.filter((c) => c >= start && c < start + 1).length;
    worst = Math.max(worst, inWindow / 2);
  }
  return worst;
}

const square = (hz: number) => (t: number) => (Math.floor(t * hz * 2) % 2 === 0 ? 1 : 0);

describe("SafetyLimiter (flash-stress synthetic signal, G15)", () => {
  it("keeps a 10 Hz full-range strobe to at most 3 flashes per second", () => {
    const input = run(square(10), 5).map(({ t }) => ({ t, v: square(10)(t) }));
    expect(maxFlashesPerSecond(input)).toBeGreaterThan(3); // the input really is a hazard
    expect(maxFlashesPerSecond(run(square(10), 5))).toBeLessThanOrEqual(3);
  });

  it("also limits a strobe that goes through an envelope first", () => {
    let env = 0;
    const limiter = new SafetyLimiter();
    const out = Array.from({ length: 5 * FPS }, (_, i) => {
      const t = i / FPS;
      env = follow(env, square(8)(t), 1 / FPS, 0.015, 0.05);
      return { t, v: limiter.limit(t, env) };
    });
    expect(maxFlashesPerSecond(out)).toBeLessThanOrEqual(3);
    expect(limiter.heldFrames()).toBeGreaterThan(0);
  });

  it("passes beats at 2 per second unchanged", () => {
    const pulse = square(2);
    for (const { t, v } of run(pulse, 4)) expect(v).toBe(pulse(t));
  });

  it("passes small fast changes unchanged", () => {
    const wobble = (t: number) => 0.5 + 0.04 * Math.sin(2 * Math.PI * 15 * t);
    for (const { t, v } of run(wobble, 2)) expect(v).toBeCloseTo(wobble(t), 12);
  });

  it("clamps requests into 0-1", () => {
    const limiter = new SafetyLimiter();
    expect(limiter.limit(0, -1)).toBe(0);
    expect(limiter.limit(1, 2)).toBe(1);
  });
});

describe("follow", () => {
  it("is frame-rate independent", () => {
    let coarse = 0;
    coarse = follow(coarse, 1, 0.1, 0.05, 0.2);
    let fine = 0;
    for (let i = 0; i < 10; i++) fine = follow(fine, 1, 0.01, 0.05, 0.2);
    expect(fine).toBeCloseTo(coarse, 12);
    expect(coarse).toBeCloseTo(1 - Math.exp(-2), 12);
  });

  it("rises with the attack time and falls with the release time", () => {
    expect(follow(0, 1, 0.05, 0.05, 0.5)).toBeCloseTo(1 - Math.exp(-1), 12);
    expect(follow(1, 0, 0.05, 0.05, 0.5)).toBeCloseTo(Math.exp(-0.1), 12);
    expect(follow(0, 1, 0.01, 0, 0.5)).toBe(1);
    expect(follow(0.3, 1, 0, 0.05, 0.5)).toBe(0.3);
  });
});
