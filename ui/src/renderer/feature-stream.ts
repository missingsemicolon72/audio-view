import { Channel, invoke } from "@tauri-apps/api/core";
import type { FeatureFrame } from "../shared/FeatureFrame";
import type { IpcSummary } from "./ipc-stats";
import { ArrivalWindow, isFeatureFrame } from "./live-frames";

/** Arrivals kept for the delivery statistics: 10 s at 60 frames/s. */
const STATS_WINDOW_FRAMES = 600;

export interface FeatureStream {
  received(): number;
  /** Messages that were not a valid FeatureFrame. */
  badMessages(): number;
  latest(): FeatureFrame | null;
  /** Kick, snare and hat events seen since the stream started (§6.3). */
  onsetCounts(): OnsetCounts;
  /** Rate, loss and delivery jitter over the last {@link STATS_WINDOW_FRAMES} frames. */
  summary(): IpcSummary;
}

export interface OnsetCounts {
  kick: number;
  snare: number;
  hat: number;
}

/**
 * Asks the shell to start the audio engine and receives its FeatureFrames (ADR 002).
 * @param onFrame called with every valid frame and its arrival time (`performance.now()`)
 */
export async function startFeatureStream(
  onFrame?: (frame: FeatureFrame, arrivalMs: number) => void,
): Promise<FeatureStream> {
  const arrivals = new ArrivalWindow(STATS_WINDOW_FRAMES);
  let received = 0;
  let bad = 0;
  let latest: FeatureFrame | null = null;
  const onsets: OnsetCounts = { kick: 0, snare: 0, hat: 0 };

  const channel = new Channel<unknown>((message) => {
    const arrivalMs = performance.now();
    if (!isFeatureFrame(message)) {
      bad += 1;
      return;
    }
    received += 1;
    latest = message;
    onsets.kick += Number(message.onset.kick);
    onsets.snare += Number(message.onset.snare);
    onsets.hat += Number(message.onset.hat);
    arrivals.push(message.seq, message.t * 1000, arrivalMs);
    onFrame?.(message, arrivalMs);
  });
  await invoke("start_feature_stream", { onFrame: channel });

  return {
    received: () => received,
    badMessages: () => bad,
    latest: () => latest,
    onsetCounts: () => ({ ...onsets }),
    summary: () => arrivals.summary(),
  };
}
