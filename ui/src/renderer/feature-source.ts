import type { FeatureFrame } from "../shared/FeatureFrame";

/**
 * Where the renderer gets its FeatureFrames (CLAUDE.md §4.2). Two implementations:
 * {@link JitterBuffer} for live frames from the shell, and {@link TimelineSource} for a fixed
 * list of frames (browser dev mode, deterministic checks).
 */
export interface FeatureSource {
  /** The frame to show at page time `nowMs` (`performance.now()`), or null for none. */
  frameAt(nowMs: number): FeatureFrame | null;
}

export interface JitterBufferOptions {
  /** Frames kept; must cover the longest visual delay plus `holdMs`. */
  capacity: number;
  /**
   * Extra hold-back beyond the fastest delivery, ms. Frames arrive up to about 14 ms later
   * than the fastest one (ADR 002, M1 task 4); holding them back that long means the frame for
   * "now" has always arrived, so playback is smooth instead of stuttering.
   */
  holdMs: number;
  /** If the newest frame old enough to show is older than this, show nothing, ms. */
  staleMs: number;
  /**
   * Drum events on frames the page skipped are carried to the frame shown next, if those frames
   * are at most this much older than it, ms. Longer ago (a hidden window that came back, a
   * stalled stream) a hit would only look like a stray pulse.
   */
  carryMs: number;
}
export const DEFAULT_JITTER_BUFFER: JitterBufferOptions = {
  // 500 ms maximum visual delay (§4.4) + hold, at 60 frames/s, with room to spare.
  capacity: 64,
  holdMs: 15,
  staleMs: 250,
  // The renderer treats a pause longer than 100 ms as 100 ms (`MAX_DT_S` in main.ts).
  carryMs: 100,
};

/** Whether a frame carries any drum event. */
function hasEvents(frame: FeatureFrame): boolean {
  const o = frame.onset;
  return o.kick || o.snare || o.hat || o.strength > 0;
}

/** A copy of `into` that also has the events of `from`: flags are OR-ed, strengths take the
 * larger, as the engine does when it thins frames (viz-engine `PendingOnsets`). */
function withEventsOf(into: FeatureFrame, from: FeatureFrame): FeatureFrame {
  return {
    ...into,
    bandOnset: into.bandOnset.map((s, i) => Math.max(s, from.bandOnset[i] ?? 0)),
    onset: {
      strength: Math.max(into.onset.strength, from.onset.strength),
      kick: into.onset.kick || from.onset.kick,
      snare: into.onset.snare || from.onset.snare,
      hat: into.onset.hat || from.onset.hat,
    },
  };
}

/**
 * Live frames, shown at a steady delay (§4.4). The engine and the page have different clocks;
 * the offset between them is taken from the fastest delivery among the kept frames (arrival
 * time minus capture time), so no clock synchronisation is needed.
 */
export class JitterBuffer implements FeatureSource {
  private readonly frames: (FeatureFrame | null)[];
  private readonly offsetsMs: Float64Array;
  private next = 0;
  private count = 0;
  /** User visual delay (§4.4), ms. */
  delayMs = 0;
  /** `seq` of the frame handed out last, null before the first. */
  private lastShownSeq: number | null = null;

  constructor(readonly options: JitterBufferOptions = DEFAULT_JITTER_BUFFER) {
    this.frames = new Array<FeatureFrame | null>(options.capacity).fill(null);
    this.offsetsMs = new Float64Array(options.capacity);
  }

  /** Adds a frame; frames must come in the order the engine sent them. */
  push(frame: FeatureFrame, arrivalMs: number): void {
    const i = this.next;
    this.frames[i] = frame;
    this.offsetsMs[i] = arrivalMs - frame.t * 1000;
    this.next = (i + 1) % this.options.capacity;
    this.count = Math.min(this.count + 1, this.options.capacity);
  }

  /** Page clock minus engine clock for the fastest kept frame, ms; null when empty. */
  clockOffsetMs(): number | null {
    if (this.count === 0) return null;
    let best = Number.POSITIVE_INFINITY;
    for (let k = 0; k < this.count; k++) {
      best = Math.min(best, this.offsetsMs[this.index(k)] ?? best);
    }
    return best;
  }

  /**
   * How long before `nowMs` the engine captured `frame`, in page time: the delay the picture
   * has in total (hold-back, visual delay, and where the frame fell among the kept ones).
   */
  ageMs(frame: FeatureFrame, nowMs: number): number | null {
    const offset = this.clockOffsetMs();
    return offset === null ? null : nowMs - (frame.t * 1000 + offset);
  }

  /**
   * The frame to show at `nowMs`. Call it once per picture drawn, with `nowMs` increasing: it
   * remembers which frame it handed out last. If the page skipped frames since then (the
   * display and the engine tick at about 60 Hz on separate clocks, so now and then one is
   * skipped), their drum events are carried onto the frame returned, so no hit is lost. A frame
   * shown again (a display faster than 60 Hz) is returned as it is.
   */
  frameAt(nowMs: number): FeatureFrame | null {
    const offset = this.clockOffsetMs();
    if (offset === null) return null;
    // Latest capture time (engine clock, ms) that may be shown now.
    const showUpToMs = nowMs - this.options.holdMs - this.delayMs - offset;
    for (let k = this.count - 1; k >= 0; k--) {
      const frame = this.frames[this.index(k)];
      if (frame === null || frame === undefined) continue;
      const tMs = frame.t * 1000;
      if (tMs <= showUpToMs)
        return showUpToMs - tMs > this.options.staleMs ? null : this.hand(frame);
    }
    return null;
  }

  /** Records `frame` as shown and adds the events of any frames skipped before it. */
  private hand(frame: FeatureFrame): FeatureFrame {
    const last = this.lastShownSeq;
    this.lastShownSeq = frame.seq;
    // The first frame, the same one again, the next one, or one further back (the visual delay
    // was raised): nothing was skipped.
    if (last === null || frame.seq <= last + 1) return frame;
    const oldestS = frame.t - this.options.carryMs / 1000;
    let carried = frame;
    for (let k = 0; k < this.count; k++) {
      const skipped = this.frames[this.index(k)];
      if (skipped === null || skipped === undefined) continue;
      if (skipped.seq <= last || skipped.seq >= frame.seq || skipped.t < oldestS) continue;
      if (hasEvents(skipped)) carried = withEventsOf(carried, skipped);
    }
    return carried;
  }

  /** Ring index of the k-th kept frame, oldest first. */
  private index(k: number): number {
    const capacity = this.options.capacity;
    return (this.next - this.count + k + capacity * 2) % capacity;
  }
}

/** Plays a fixed list of frames (sorted by `t`, starting near 0) in a loop of `durationS`. */
export class TimelineSource implements FeatureSource {
  constructor(
    private readonly frames: readonly FeatureFrame[],
    private readonly durationS: number,
  ) {}

  frameAt(nowMs: number): FeatureFrame | null {
    return this.frameAtTime((((nowMs / 1000) % this.durationS) + this.durationS) % this.durationS);
  }

  /** The last frame at or before `tS` seconds into the timeline, for explicit time stepping. */
  frameAtTime(tS: number): FeatureFrame | null {
    let low = 0;
    let high = this.frames.length - 1;
    let found: FeatureFrame | null = null;
    while (low <= high) {
      const mid = (low + high) >> 1;
      const frame = this.frames[mid];
      if (frame === undefined) break;
      if (frame.t <= tS) {
        found = frame;
        low = mid + 1;
      } else {
        high = mid - 1;
      }
    }
    return found;
  }
}
