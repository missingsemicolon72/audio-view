/** Summary of a list of timings, all in milliseconds. */
export interface Distribution {
  mean: number;
  p50: number;
  p95: number;
  p99: number;
  max: number;
}

const EMPTY: Distribution = { mean: 0, p50: 0, p95: 0, p99: 0, max: 0 };

/** How many of the most recent frames the summary covers (30 s at 60 fps). */
export const HISTORY_FRAMES = 1800;

/** A frame interval above this counts as a missed 60 Hz frame (about 1.5 refresh periods). */
export const MISSED_FRAME_MS = 25;

/**
 * Nearest-rank percentile of an ascending list.
 * @param sorted values in ascending order
 * @param p percentile between 0 and 100
 */
export function percentile(sorted: readonly number[], p: number): number {
  if (sorted.length === 0) return 0;
  const rank = Math.ceil((p / 100) * sorted.length);
  return sorted[Math.min(sorted.length - 1, Math.max(0, rank - 1))] ?? 0;
}

export function distribution(values: readonly number[]): Distribution {
  if (values.length === 0) return EMPTY;
  const sorted = [...values].sort((a, b) => a - b);
  const sum = sorted.reduce((total, v) => total + v, 0);
  return {
    mean: sum / sorted.length,
    p50: percentile(sorted, 50),
    p95: percentile(sorted, 95),
    p99: percentile(sorted, 99),
    max: sorted[sorted.length - 1] ?? 0,
  };
}

export interface FrameSummary {
  frames: number;
  /** Time between consecutive animation frames. */
  intervalMs: Distribution;
  /** Main-thread time spent in our own update + draw calls (not GPU time). */
  jsMs: Distribution;
  /** Frames whose interval exceeded MISSED_FRAME_MS. */
  missedFrames: number;
  /** Frames per second over the whole history window. */
  fps: number;
}

/** Collects the last HISTORY_FRAMES frame timings. */
export class FrameStats {
  private intervals: number[] = [];
  private js: number[] = [];
  private total = 0;

  /**
   * @param intervalMs time since the previous animation frame
   * @param jsMs main-thread time our code used in this frame
   */
  record(intervalMs: number, jsMs: number): void {
    this.intervals.push(intervalMs);
    this.js.push(jsMs);
    this.total += 1;
    if (this.intervals.length > HISTORY_FRAMES) {
      this.intervals.shift();
      this.js.shift();
    }
  }

  /** Total frames recorded since the start, including ones that left the history window. */
  get frames(): number {
    return this.total;
  }

  summary(): FrameSummary {
    const intervalSum = this.intervals.reduce((total, v) => total + v, 0);
    return {
      frames: this.total,
      intervalMs: distribution(this.intervals),
      jsMs: distribution(this.js),
      missedFrames: this.intervals.filter((v) => v > MISSED_FRAME_MS).length,
      fps: intervalSum > 0 ? (this.intervals.length / intervalSum) * 1000 : 0,
    };
  }
}
