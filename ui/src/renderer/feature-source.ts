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
}
export const DEFAULT_JITTER_BUFFER: JitterBufferOptions = {
  // 500 ms maximum visual delay (§4.4) + hold, at 60 frames/s, with room to spare.
  capacity: 64,
  holdMs: 15,
  staleMs: 250,
};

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

  frameAt(nowMs: number): FeatureFrame | null {
    const offset = this.clockOffsetMs();
    if (offset === null) return null;
    // Latest capture time (engine clock, ms) that may be shown now.
    const showUpToMs = nowMs - this.options.holdMs - this.delayMs - offset;
    for (let k = this.count - 1; k >= 0; k--) {
      const frame = this.frames[this.index(k)];
      if (frame === null || frame === undefined) continue;
      const tMs = frame.t * 1000;
      if (tMs <= showUpToMs) return showUpToMs - tMs > this.options.staleMs ? null : frame;
    }
    return null;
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
