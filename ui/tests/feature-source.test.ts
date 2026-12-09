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

const options = { capacity: 64, holdMs: 15, staleMs: 250, carryMs: 100 };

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

describe("JitterBuffer event carry", () => {
  /** Frames 0-39, captured 5 ms before arrival, with the given events on some of them. */
  function withEvents(events: Record<number, Partial<FeatureFrame>>): JitterBuffer {
    const b = new JitterBuffer(options);
    for (let seq = 0; seq < 40; seq++) {
      b.push({ ...frame(seq), ...events[seq] }, 1000 + seq * PERIOD_MS + 5);
    }
    return b;
  }
  const hit = (
    strength: number,
    band: number,
    kind: "kick" | "snare" | "hat",
  ): Partial<FeatureFrame> => ({
    bandOnset: Array.from({ length: 6 }, (_, i) => (i === band ? strength : 0)),
    onset: { strength, kick: kind === "kick", snare: kind === "snare", hat: kind === "hat" },
  });
  /** Page time at which frame `seq` becomes showable (0.5 ms of margin for rounding). */
  const at = (seq: number): number => 1005.5 + seq * PERIOD_MS + 15;

  it("carries the events of a skipped frame onto the next one shown", () => {
    const b = withEvents({ 10: hit(0.8, 1, "kick") });
    expect(b.frameAt(at(9))?.onset.kick).toBe(false);
    const shown = b.frameAt(at(11));
    expect(shown?.seq).toBe(11);
    expect(shown?.onset).toEqual({ strength: 0.8, kick: true, snare: false, hat: false });
    expect(shown?.bandOnset[1]).toBe(0.8);
    // Only the copy shown has it: the stored frames are not changed.
    expect(b.frameAt(at(12))?.onset.kick).toBe(false);
  });

  it("merges several skipped frames the way the engine thins frames", () => {
    const b = withEvents({
      10: hit(0.4, 1, "kick"),
      11: hit(0.9, 5, "hat"),
      12: { ...hit(0.5, 3, "snare") },
      13: hit(0.7, 1, "kick"),
    });
    b.frameAt(at(9));
    const shown = b.frameAt(at(14));
    expect(shown?.onset).toEqual({ strength: 0.9, kick: true, snare: true, hat: true });
    expect(shown?.bandOnset).toEqual([0, 0.7, 0, 0.5, 0, 0.9]);
    // The frame's own events are kept too.
    const own = withEvents({ 10: hit(0.3, 0, "kick"), 12: hit(0.6, 5, "hat") });
    own.frameAt(at(9));
    expect(own.frameAt(at(12))?.onset).toMatchObject({ kick: true, hat: true, strength: 0.6 });
  });

  it("hands a frame that is shown again back as it was, with nothing added", () => {
    const b = withEvents({ 10: hit(0.8, 1, "kick") });
    const first = b.frameAt(at(10));
    const again = b.frameAt(at(10) + 4);
    expect(again).toBe(first);
    expect(again?.seq).toBe(10);
  });

  it("does not copy a frame when nothing was skipped or the skipped frames were quiet", () => {
    const b = withEvents({ 20: hit(0.8, 1, "kick") });
    const nine = b.frameAt(at(9));
    expect(b.frameAt(at(10))).not.toBe(nine);
    // Frames 11-14 were skipped but had no events: the next frame is handed out itself.
    const fifteen = b.frameAt(at(15));
    expect(fifteen?.onset.kick).toBe(false);
    expect(fifteen?.seq).toBe(15);
    expect(b.frameAt(at(15))).toBe(fifteen);
  });

  it("leaves out hits older than the carry window, such as after a pause", () => {
    const b = withEvents({ 10: hit(0.8, 1, "kick"), 25: hit(0.5, 1, "kick") });
    b.frameAt(at(9));
    // Frame 10 is 20 frames (333 ms) behind frame 30, so it is dropped; 25 is 83 ms behind.
    const shown = b.frameAt(at(30));
    expect(shown?.onset.kick).toBe(true);
    expect(shown?.onset.strength).toBe(0.5);
    const late = withEvents({ 10: hit(0.8, 1, "kick") });
    late.frameAt(at(9));
    expect(late.frameAt(at(30))?.onset.kick).toBe(false);
  });

  it("does not replay events when the visual delay is raised and the picture steps back", () => {
    const b = withEvents({ 10: hit(0.8, 1, "kick") });
    b.frameAt(at(20));
    b.delayMs = 5 * PERIOD_MS;
    const back = b.frameAt(at(20));
    expect(back?.seq).toBe(15);
    expect(back?.onset.kick).toBe(false);
    b.delayMs = 0;
    // And going forward again skips 16-19, which have no events.
    expect(b.frameAt(at(20))?.onset.kick).toBe(false);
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
