import type { FeatureFrame } from "../shared/FeatureFrame";
import { summarizeIpc, type IpcArrival, type IpcSummary } from "./ipc-stats";

/** Checks the parts of a FeatureFrame the page relies on, so a malformed message is counted
 * instead of breaking the render loop. */
export function isFeatureFrame(value: unknown): value is FeatureFrame {
  if (typeof value !== "object" || value === null) return false;
  const f = value as Record<string, unknown>;
  const level = f.level;
  return (
    typeof f.schemaVersion === "number" &&
    typeof f.t === "number" &&
    typeof f.seq === "number" &&
    Array.isArray(f.bands) &&
    Array.isArray(f.spectrum) &&
    typeof level === "object" &&
    level !== null &&
    typeof (level as Record<string, unknown>).silent === "boolean"
  );
}

/**
 * The most recent arrivals, in preallocated arrays, for delivery statistics.
 *
 * Each entry pairs a frame's capture time (`t`, engine clock) with its arrival time (page
 * clock). Passed to {@link summarizeIpc} as the "send" time, `t` makes the result end-to-end:
 * the jitter includes the engine's own timing as well as the channel's, which is what the
 * renderer's jitter buffer has to absorb.
 */
export class ArrivalWindow {
  private readonly seqs: Float64Array;
  private readonly sourceMs: Float64Array;
  private readonly arrivalMs: Float64Array;
  private next = 0;
  private count = 0;

  constructor(readonly capacity: number) {
    this.seqs = new Float64Array(capacity);
    this.sourceMs = new Float64Array(capacity);
    this.arrivalMs = new Float64Array(capacity);
  }

  push(seq: number, sourceMs: number, arrivalMs: number): void {
    const i = this.next;
    this.seqs[i] = seq;
    this.sourceMs[i] = sourceMs;
    this.arrivalMs[i] = arrivalMs;
    this.next = (i + 1) % this.capacity;
    this.count = Math.min(this.count + 1, this.capacity);
  }

  /** Kept arrivals, oldest first. */
  list(): IpcArrival[] {
    const start = (this.next - this.count + this.capacity) % this.capacity;
    const out: IpcArrival[] = [];
    for (let k = 0; k < this.count; k++) {
      const i = (start + k) % this.capacity;
      out.push({
        seq: this.seqs[i] ?? 0,
        sendMs: this.sourceMs[i] ?? 0,
        arrivalMs: this.arrivalMs[i] ?? 0,
      });
    }
    return out;
  }

  /** Statistics over the kept arrivals. Frames missing from their sequence range count as lost. */
  summary(): IpcSummary {
    const list = this.list();
    let low = Number.POSITIVE_INFINITY;
    let high = Number.NEGATIVE_INFINITY;
    for (const a of list) {
      low = Math.min(low, a.seq);
      high = Math.max(high, a.seq);
    }
    return summarizeIpc(list, list.length === 0 ? 0 : high - low + 1);
  }
}
