import { invoke } from "@tauri-apps/api/core";

/** What the `get_control_state` command returns; hand-written, matches src-tauri/src/overlay.rs. */
export interface ControlState {
  visualDelayMs: number;
  maxVisualDelayMs: number;
  visualDelayStepMs: number;
  /** `--delay-self-test`: the page moves its own slider. */
  delaySelfTest: boolean;
  /** Set while the audible calibration click track plays (`--calibrate`), otherwise null. */
  calibration: { periodS: number; amplitude: number } | null;
}

/** False when the page is opened in a plain browser instead of the AudioView shell. */
export const inTauri = "__TAURI_INTERNALS__" in window;

export function getControlState(): Promise<ControlState> {
  if (!inTauri) return Promise.reject(new Error("not running inside the AudioView shell"));
  return invoke<ControlState>("get_control_state");
}

/** Asks the shell to apply a new visual delay (§4.4); the overlay picks it up live. */
export function setVisualDelay(ms: number): Promise<void> {
  return invoke("set_visual_delay", { ms });
}
