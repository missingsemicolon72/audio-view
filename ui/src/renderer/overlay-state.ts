// Names and payloads shared with src-tauri/src/overlay.rs, hand-written. FeatureFrame itself
// is generated from Rust (ui/src/shared); these small shell-only types are not.

/** Event the shell sends whenever click-through changes. */
export const OVERLAY_STATE_EVENT = "overlay-state";

export interface OverlayState {
  clickThrough: boolean;
}

/** What the page draws: the bass visual, the S1 test pattern, or nothing (GPU diagnostic). */
export type RenderMode = "bass" | "pattern" | "blank";

/** Where frames come from: the audio engine, or the built-in synthetic kick timeline. */
export type SourceKind = "live" | "timeline";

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
  source: SourceKind;
  /** Read back the drawn pixels for the run report (`--pixel-probe`). */
  pixelProbe: boolean;
  /** The IPC test to run, or null for none. */
  ipcTest: IpcTestConfig | null;
}
