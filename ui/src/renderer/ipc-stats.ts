import { distribution, type Distribution } from "./frame-stats";

/** One frame as seen by the page. */
export interface IpcArrival {
  seq: number;
  /** Send time on the shell's clock, in ms. */
  sendMs: number;
  /** Arrival time on the page's clock (`performance.now()`), in ms. */
  arrivalMs: number;
}

export interface IpcSummary {
  expected: number;
  received: number;
  lost: number;
  /** Frames that arrived after a frame with a higher sequence number. */
  outOfOrder: number;
  duplicates: number;
  /** Spacing of the sender's timestamps: how regular the Rust side was. */
  sendIntervalMs: Distribution;
  /** Spacing of arrivals in the page. */
  arrivalIntervalMs: Distribution;
  /** |arrival spacing - send spacing| for consecutive frames: the jitter the channel adds. */
  jitterMs: Distribution;
  /**
   * One-way latency above the fastest frame. The two clocks have different zero points, so
   * only the excess over the best case is meaningful.
   */
  latencyAboveBestMs: Distribution;
}

/** Summarises arrivals, given in the order they arrived. */
export function summarizeIpc(arrivals: readonly IpcArrival[], expected: number): IpcSummary {
  const seen = new Set<number>();
  let duplicates = 0;
  let outOfOrder = 0;
  let highestSeq = -1;
  const sendIntervals: number[] = [];
  const arrivalIntervals: number[] = [];
  const jitter: number[] = [];
  const latencies: number[] = [];
  let previous: IpcArrival | undefined;

  for (const a of arrivals) {
    if (seen.has(a.seq)) {
      duplicates += 1;
      continue;
    }
    seen.add(a.seq);
    if (a.seq < highestSeq) outOfOrder += 1;
    highestSeq = Math.max(highestSeq, a.seq);
    latencies.push(a.arrivalMs - a.sendMs);
    if (previous !== undefined) {
      arrivalIntervals.push(a.arrivalMs - previous.arrivalMs);
      // Only neighbours in sequence say anything about added jitter; a gap means a lost frame.
      if (a.seq === previous.seq + 1) {
        const sendInterval = a.sendMs - previous.sendMs;
        sendIntervals.push(sendInterval);
        jitter.push(Math.abs(a.arrivalMs - previous.arrivalMs - sendInterval));
      }
    }
    previous = a;
  }

  const best = latencies.reduce((min, l) => Math.min(min, l), Number.POSITIVE_INFINITY);
  return {
    expected,
    received: seen.size,
    lost: Math.max(0, expected - seen.size),
    outOfOrder,
    duplicates,
    sendIntervalMs: distribution(sendIntervals),
    arrivalIntervalMs: distribution(arrivalIntervals),
    jitterMs: distribution(jitter),
    latencyAboveBestMs: distribution(latencies.map((l) => l - best)),
  };
}
