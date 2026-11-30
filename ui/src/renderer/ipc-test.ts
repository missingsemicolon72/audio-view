import { Channel, invoke } from "@tauri-apps/api/core";
import { summarizeIpc, type IpcArrival, type IpcSummary } from "./ipc-stats";
import type { IpcTestConfig } from "./overlay-state";

/** Byte offsets in a raw frame; must match src-tauri/src/ipc_test.rs. */
const RAW_SEQ_OFFSET = 0;
const RAW_SEND_MS_OFFSET = 8;
/** After the planned length, wait this long for stragglers before calling the test done, ms. */
const FINISH_GRACE_MS = 2000;

interface JsonFrame {
  seq: number;
  tSendMs: number;
}

function isJsonFrame(value: unknown): value is JsonFrame {
  if (typeof value !== "object" || value === null) return false;
  const fields = value as Record<string, unknown>;
  return typeof fields.seq === "number" && typeof fields.tSendMs === "number";
}

export interface IpcTestRun {
  readonly config: IpcTestConfig;
  readonly expected: number;
  received(): number;
  /** Messages that were neither an ArrayBuffer nor a valid JSON frame. */
  badMessages(): number;
  /** Size of the last raw frame in bytes, 0 for JSON. */
  rawBytesPerFrame(): number;
  finished(nowMs: number): boolean;
  summary(): IpcSummary;
}

/**
 * Starts the shell's IPC sender and records the arrival time of every frame. The handler
 * only stores numbers into preallocated arrays, so the measurement adds little work per frame.
 */
export async function startIpcTest(config: IpcTestConfig): Promise<IpcTestRun> {
  const expected = config.hz * config.seconds;
  const seqs = new Float64Array(expected);
  const sends = new Float64Array(expected);
  const arrivals = new Float64Array(expected);
  let count = 0;
  let bad = 0;
  let rawBytes = 0;

  const channel = new Channel<unknown>((message) => {
    const arrivalMs = performance.now();
    let seq: number;
    let sendMs: number;
    if (message instanceof ArrayBuffer) {
      const view = new DataView(message);
      seq = view.getUint32(RAW_SEQ_OFFSET, true);
      sendMs = view.getFloat64(RAW_SEND_MS_OFFSET, true);
      rawBytes = message.byteLength;
    } else if (isJsonFrame(message)) {
      seq = message.seq;
      sendMs = message.tSendMs;
    } else {
      bad += 1;
      return;
    }
    if (count < expected) {
      seqs[count] = seq;
      sends[count] = sendMs;
      arrivals[count] = arrivalMs;
      count += 1;
    }
  });

  const startedMs = performance.now();
  await invoke("start_ipc_test", { onFrame: channel });

  return {
    config,
    expected,
    received: () => count,
    badMessages: () => bad,
    rawBytesPerFrame: () => rawBytes,
    finished: (nowMs) =>
      count >= expected || nowMs > startedMs + config.seconds * 1000 + FINISH_GRACE_MS,
    summary: () => {
      const list: IpcArrival[] = [];
      for (let i = 0; i < count; i++) {
        list.push({ seq: seqs[i] ?? 0, sendMs: sends[i] ?? 0, arrivalMs: arrivals[i] ?? 0 });
      }
      return summarizeIpc(list, expected);
    },
  };
}
