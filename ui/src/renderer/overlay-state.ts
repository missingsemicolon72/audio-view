// Names and payloads shared with src-tauri/src/overlay.rs, hand-written. FeatureFrame itself
// is generated from Rust (ui/src/shared); these small shell-only types are not.

/** Event the shell sends whenever click-through changes. */
export const OVERLAY_STATE_EVENT = "overlay-state";
/** Event the shell sends whenever the HUD hotkey is pressed (or its self-test timer fires). */
export const HUD_STATE_EVENT = "hud-state";

/** Event the shell sends whenever the control window changes the visual delay. */
export const DELAY_STATE_EVENT = "delay-state";

export interface OverlayState {
  clickThrough: boolean;
}

export interface DelayState {
  /** Visual delay in milliseconds (§4.4). */
  visualDelayMs: number;
}

export interface HudState {
  visible: boolean;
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

/** The calibration click track (`--calibrate`), as the shell reports it while it plays. */
export interface CalibrationInfo {
  /** Seconds between thumps. */
  periodS: number;
  /** Peak level of a thump, linear 0 to 1. */
  amplitude: number;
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
  /** Whether the HUD starts shown. */
  hud: boolean;
  /** Whether the glow goes through the flash limiter (G15). False only for the dev test
   * `--flash-limiter off`; the HUD then says so. */
  flashLimiter: boolean;
  /** The visual delay at startup, ms. */
  visualDelayMs: number;
  /** Set while the click track plays (audible calibration mode), otherwise null. */
  calibration: CalibrationInfo | null;
  /** Save pictures of the overlay's own canvases (`--snapshot-dir`). */
  snapshots: boolean;
  /** The IPC test to run, or null for none. */
  ipcTest: IpcTestConfig | null;
}
