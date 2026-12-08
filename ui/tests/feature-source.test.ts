import { describe, expect, it } from "vitest";
import type { FeatureFrame } from "../src/shared/FeatureFrame";
import { JitterBuffer, TimelineSource } from "../src/renderer/feature-source";
import { KICK_TIMELINE, kickTimeline, kickTimelineDuration } from "../src/renderer/timeline";
import { makeFrame } from "./frame-fixture";

const PERIOD_MS = 1000 / 60;

function frame(seq: number): FeatureFrame {
  return makeFrame({ t: (seq * PERIOD_MS) / 1000, seq });
}

/** Page clock = engine clock + 1000 ms; frame n arrives `delay(n)` ms after its capture. */
function fill(buffer: JitterBuffer, count: number, delay: (seq: number) => number): void {
  for (let seq = 0; seq < count; seq++) {
    buffer.push(frame(seq), 1000 + seq * PERIOD_MS + delay(seq));
  }
}

const options = { capacity: 64, holdMs: 15, staleMs: 250 };

describe("JitterBuffer", () => {
  it("shows nothing before the first frame", () => {
    expect(new JitterBuffer(options).frameAt(5000)).toBeNull();
  });

  it("takes the clock offset from the fastest delivery", () => {
    const b = new JitterBuffer(options);
    fill(b, 30, (seq) => (seq % 3 === 0 ? 2 : 12));
    expect(b.clockOffsetMs()).toBeCloseTo(1002, 9);
  });

  it("shows the newest frame captured at least hold + delay before now", () => {
    const b = new JitterBuffer(options);
    fill(b, 30, () => 5);
    // Page time of capture for frame n is 1005 + n * period; hold is 15 ms.
    const now = 1005 + 20 * PERIOD_MS + 15;
    expect(b.frameAt(now)?.seq).toBe(20);
    expect(b.frameAt(now - 1)?.seq).toBe(19);
    b.delayMs = 5 * PERIOD_MS;
    expect(b.frameAt(now)?.seq).toBe(15);
  });

  it("is not thrown by late frames, as long as they are within the hold", () => {
    const b = new JitterBuffer(options);
    fill(b, 40, (seq) => (seq % 2 === 0 ? 1 : 13));
    const shown: number[] = [];
    for (let k = 20; k < 35; k++) shown.push(b.frameAt(1001 + k * PERIOD_MS + 15)?.seq ?? -1);
    expect(shown).toEqual(Array.from({ length: 15 }, (_, i) => 20 + i));
  });

  it("shows nothing once the stream has stalled", () => {
    const b = new JitterBuffer(options);
    fill(b, 10, () => 5);
    const lastShowable = 1005 + 9 * PERIOD_MS + 15;
    expect(b.frameAt(lastShowable + 200)?.seq).toBe(9);
    expect(b.frameAt(lastShowable + 300)).toBeNull();
  });
});

describe("TimelineSource and the kick timeline", () => {
  const frames = kickTimeline();
  const duration = kickTimelineDuration();
  const source = new TimelineSource(frames, duration);
  const k = KICK_TIMELINE;

  it("has one frame per 1/60 s over the whole duration", () => {
    expect(frames.length).toBe(Math.round(duration * k.frameRateHz));
    expect(frames.every((f, i) => f.seq === i)).toBe(true);
  });

  it("is silent before and after the kicks, and peaks on the beats", () => {
    expect(source.frameAtTime(1)?.level.silent).toBe(true);
    expect(source.frameAtTime(duration - 0.5)?.level.silent).toBe(true);
    const onBeat = source.frameAtTime(k.silenceBeforeS + 1.0);
    const betweenBeats = source.frameAtTime(k.silenceBeforeS + 1.25);
    expect(onBeat?.bands[1]).toBeCloseTo(k.kickPeak, 6);
    expect(betweenBeats?.bands[1] ?? 1).toBeLessThan(0.3);
  });

  it("has exactly one kick event per beat, on the beat, and none in silence", () => {
    const kicks = frames.filter((f) => f.onset.kick);
    const beats = Math.round(k.kicksS * (k.bpm / 60));
    expect(kicks).toHaveLength(beats);
    kicks.forEach((f, i) => {
      expect(f.t).toBeCloseTo(k.silenceBeforeS + (i * 60) / k.bpm, 9);
      expect(f.onset.strength).toBe(1);
      expect(f.bandOnset.slice(0, 2)).toEqual([1, 1]);
      expect(f.bandOnset.slice(2).every((s) => s === 0)).toBe(true);
    });
    expect(frames.filter((f) => f.level.silent).every((f) => !f.onset.kick)).toBe(true);
    expect(frames.every((f) => !f.onset.snare && !f.onset.hat)).toBe(true);
  });

  it("loops, and finds frames by time", () => {
    expect(source.frameAt((duration + 3) * 1000)?.seq).toBe(source.frameAtTime(3)?.seq);
    expect(source.frameAtTime(-1)).toBeNull();
  });
});
