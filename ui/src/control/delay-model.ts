/** Slider limits, from the shell (`src-tauri/src/control.rs` is the one place they are set). */
export interface DelayRange {
  min: number;
  max: number;
  step: number;
}

/** Clamps a requested visual delay into the range and rounds it to the slider step, ms. */
export function snapDelay(value: number, range: DelayRange): number {
  if (!Number.isFinite(value)) return range.min;
  const clamped = Math.min(range.max, Math.max(range.min, value));
  const snapped = range.min + Math.round((clamped - range.min) / range.step) * range.step;
  return Math.min(range.max, snapped);
}

export function formatDelay(ms: number): string {
  return `${Math.round(ms)} ms`;
}

/** Plain-words reading of the current setting, for the screen reader and the hint line. */
export function describeDelay(ms: number): string {
  return ms === 0 ? "no delay" : `picture held back ${formatDelay(ms)}`;
}

/** Self-test (`--delay-self-test`): the slider is moved through these values, ms, one per
 * interval, after one interval at its starting value. */
export const SELF_TEST_VALUES: readonly number[] = [250, 500, 0];
/** Time spent on each self-test value, ms. Long enough to measure the frame age at it. */
export const SELF_TEST_INTERVAL_MS = 4000;
