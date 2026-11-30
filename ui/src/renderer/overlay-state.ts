// Names and payloads shared with src-tauri/src/overlay.rs. Hand-written for spike S1 only; they
// are replaced by types generated from Rust with ts-rs when FeatureFrame arrives in M1.

/** Event the shell sends whenever click-through changes. */
export const OVERLAY_STATE_EVENT = "overlay-state";

export interface OverlayState {
  clickThrough: boolean;
}

/** What the page draws: the test pattern, or nothing (GPU diagnostic). */
export type RenderMode = "pattern" | "blank";

/** Settings of the spike S3 IPC test (`--ipc-test` and friends). */
export interface IpcTestConfig {
  mode: "json" | "raw";
  /** Frames per second. */
  hz: number;
  /** Test length in seconds. */
  seconds: number;
  /** f32 values per frame. */
  floats: number;
}

/** What the `get_overlay_state` command returns at startup. */
export interface OverlayStartState extends OverlayState {
  /** Milliseconds left until the shell exits by itself (G17). */
  remainingMs: number;
  render: RenderMode;
  /** Canvas buffer size relative to device pixels, 0.1 to 1. */
  renderScale: number;
  /** The IPC test to run, or null for none. */
  ipcTest: IpcTestConfig | null;
}
