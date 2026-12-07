import type { FeatureFrame } from "../../shared/FeatureFrame";
import { follow } from "../envelope";
import { SafetyLimiter } from "../safety-limiter";
import { defaults, type ParamSpec } from "../visual";

/** Tunables of the bass glow (G10); see docs/tuning-log.md. */
export const BASS_GLOW_PARAMS = [
  // Bands are relative to their own long-term level since M2 (AGC): 0.5 is typical, so a
  // steady bass is dark and only louder-than-usual bass lights the glow.
  {
    key: "bassFloor",
    label: "Bass floor",
    unit: "relative band level 0-1 (0.5 = typical)",
    min: 0,
    max: 1,
    default: 0.5,
  },
  {
    key: "bassCeiling",
    label: "Bass ceiling",
    unit: "relative band level 0-1 (0.5 = typical)",
    min: 0,
    max: 1,
    default: 0.9,
  },
  { key: "attackMs", label: "Attack", unit: "ms", min: 0, max: 200, default: 15 },
  { key: "releaseMs", label: "Release", unit: "ms", min: 10, max: 2000, default: 180 },
  { key: "maxAlpha", label: "Opacity", unit: "0-1", min: 0, max: 1, default: 0.7 },
  {
    key: "height",
    label: "Height",
    unit: "fraction of height",
    min: 0.05,
    max: 1,
    default: 0.35,
  },
  {
    key: "restHeight",
    label: "Faint height",
    unit: "fraction of Height",
    min: 0,
    max: 1,
    default: 0.35,
  },
  { key: "wave", label: "Wave", unit: "fraction of height", min: 0, max: 0.2, default: 0.03 },
] as const satisfies readonly ParamSpec[];

export type BassGlowParams = Record<(typeof BASS_GLOW_PARAMS)[number]["key"], number>;

/** Below this the glow counts as off and is set to exactly 0, so silence draws nothing.
 * At the default opacity it is under half a step of an 8-bit colour channel. */
const OFF_BELOW = 0.002;
/** Smallest floor-to-ceiling range, so a mis-set range cannot divide by zero. */
const MIN_RANGE = 0.01;

/** The non-GL part of the bass glow: bass level in, limited glow (0-1) out. */
export class BassGlowModel {
  private drive = 0;
  private envelope = 0;
  private glow = 0;

  constructor(
    readonly params: BassGlowParams = defaults(BASS_GLOW_PARAMS),
    private readonly limiter: SafetyLimiter = new SafetyLimiter(),
  ) {}

  /** Advances by `dt` seconds and returns the glow to draw, 0 to 1. */
  update(dt: number, timeS: number, frame: FeatureFrame | null): number {
    const p = this.params;
    let target = 0;
    if (frame !== null && !frame.level.silent) {
      // Kick fundamentals sit on the sub/bass border (40-100 Hz), so take the louder band.
      const bass = Math.max(frame.bands[0] ?? 0, frame.bands[1] ?? 0);
      const range = Math.max(p.bassCeiling - p.bassFloor, MIN_RANGE);
      target = Math.min(1, Math.max(0, (bass - p.bassFloor) / range));
    }
    this.drive = target;
    this.envelope = follow(this.envelope, target, dt, p.attackMs / 1000, p.releaseMs / 1000);
    if (this.envelope < OFF_BELOW) this.envelope = 0;
    // Large-area brightness always goes through the limiter (G15).
    this.glow = this.limiter.limit(timeS, this.envelope);
    return this.glow;
  }

  currentGlow(): number {
    return this.glow;
  }

  status(): Readonly<Record<string, number>> {
    return {
      drive: this.drive,
      env: this.envelope,
      glow: this.glow,
      flashes: this.limiter.flashesInWindow(),
      held: this.limiter.heldFrames(),
    };
  }
}
