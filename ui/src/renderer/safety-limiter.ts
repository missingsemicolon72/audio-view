/**
 * Photosensitivity safety for large-area brightness (CLAUDE.md §8.3, guardrail G15).
 *
 * Follows the intent of WCAG 2.3.1 "Three Flashes or Below Threshold": a flash is a pair of
 * opposing changes in brightness of at least `flashDelta`, and there may be no more than
 * `maxFlashesPerSecond` of them in any one second. Changes smaller than `flashDelta` do not
 * count and always pass. When the budget is spent, the output is held just short of another
 * large change until the oldest change leaves the one-second window.
 *
 * Minimal M1 version (ADR 004): one scalar per visual, standing in for the luminance change the
 * visual can cause on screen. M5 adds the "reduce flashing" setting, red-flash handling and the
 * full verification.
 */

export interface SafetyLimiterParams {
  /** Flashes allowed in any one-second window (WCAG 2.3.1: 3). */
  maxFlashesPerSecond: number;
  /** Smallest change that counts as half a flash, in the visual's 0-1 brightness units. */
  flashDelta: number;
}

export const DEFAULT_SAFETY_LIMITER: SafetyLimiterParams = {
  maxFlashesPerSecond: 3,
  flashDelta: 0.1,
};

/** Length of the window that flashes are counted over, seconds (WCAG: any one second). */
const WINDOW_S = 1;
/** How far short of `flashDelta` a held output stays, as a fraction of it. */
const HOLD_MARGIN = 0.05;

export class SafetyLimiter {
  /** Times (seconds) of the large changes in the current window; two make a flash. */
  private readonly changes: number[] = [];
  /** Brightness at the last turning point. */
  private extreme = 0;
  /** Direction of the last counted change: 1 rising, -1 falling. Starts dark. */
  private direction: 1 | -1 = -1;
  private holds = 0;

  constructor(private readonly params: SafetyLimiterParams = DEFAULT_SAFETY_LIMITER) {}

  /**
   * Returns the brightness allowed now for the brightness a visual asks for.
   * @param timeS monotonic time in seconds
   * @param requested 0 to 1
   */
  limit(timeS: number, requested: number): number {
    while (this.changes.length > 0 && (this.changes[0] ?? 0) <= timeS - WINDOW_S) {
      this.changes.shift();
    }
    const delta = this.params.flashDelta;
    const budget = 2 * this.params.maxFlashesPerSecond;
    let value = Math.min(1, Math.max(0, requested));

    // Still moving the same way: the turning point moves with it.
    const sameWay = this.direction === 1 ? value >= this.extreme : value <= this.extreme;
    if (sameWay) {
      this.extreme = value;
      return value;
    }
    // Turning back by less than delta is not a flash.
    if (Math.abs(value - this.extreme) < delta) return value;
    if (this.changes.length < budget) {
      this.changes.push(timeS);
      this.direction = this.direction === 1 ? -1 : 1;
      this.extreme = value;
      return value;
    }
    // Budget spent: stay just short of a counted change.
    this.holds += 1;
    const held = delta * (1 - HOLD_MARGIN);
    value = this.direction === 1 ? this.extreme - held : this.extreme + held;
    return value;
  }

  /** Flashes (pairs of large changes) in the last second. */
  flashesInWindow(): number {
    return this.changes.length / 2;
  }

  /** Frames on which the output was held back, since the start. */
  heldFrames(): number {
    return this.holds;
  }
}
