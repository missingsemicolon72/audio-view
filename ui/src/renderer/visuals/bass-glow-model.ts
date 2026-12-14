import type { SemanticValues } from "../semantics";
import { SafetyLimiter } from "../safety-limiter";
import { defaults, type ParamSpec } from "../visual";

/** Tunables of the bass glow (G10); see docs/tuning-log.md. */
export const BASS_GLOW_PARAMS = [
  // The body: a swell with bass that is louder than usual. Bass arrives relative to its own
  // long-term level (AGC), so 0.5 is usual and a steady bass adds nothing; only a bass louder
  // than that lights the body.
  {
    key: "bodyFloor",
    label: "Body starts at",
    unit: "relative bass level 0-1 (0.5 = usual)",
    min: 0,
    max: 1,
    default: 0.5,
  },
  {
    key: "bodyCeiling",
    label: "Body full at",
    unit: "relative bass level 0-1 (0.5 = usual)",
    min: 0,
    max: 1,
    default: 1,
  },
  {
    key: "bodyWeight",
    label: "Body glow",
    unit: "glow 0-1 at full body",
    min: 0,
    max: 1,
    default: 0.2,
  },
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

/** Smallest floor-to-ceiling range, so a mis-set range cannot divide by zero. */
const MIN_RANGE = 0.01;

/**
 * The non-GL part of the bass glow: Semantics in, limited glow (0-1) out. The kick pulse
 * (`punch`) lands each hit, the body follows the bass level, and the two combine so that a
 * pulse lifts the glow by its share of what is left up to full: loud bass leaves less room, so
 * it cannot pin the glow flat, and a hit still shows on top of it.
 */
export class BassGlowModel {
  private body = 0;
  private drive = 0;
  private glow = 0;

  /**
   * @param enforceLimit whether the glow drawn is the limiter's output (G15). Always true,
   * except for the dev test `--flash-limiter off`, which the HUD announces. With it off the
   * limiter still runs, so `held` counts the frames it would have held back.
   */
  constructor(
    readonly params: BassGlowParams = defaults(BASS_GLOW_PARAMS),
    private readonly limiter: SafetyLimiter = new SafetyLimiter(),
    private readonly enforceLimit: boolean = true,
  ) {}

  /** Returns the glow to draw, 0 to 1, for the semantics at page time `timeS`. */
  update(timeS: number, semantics: SemanticValues): number {
    const p = this.params;
    const range = Math.max(p.bodyCeiling - p.bodyFloor, MIN_RANGE);
    const swell = Math.min(1, Math.max(0, (semantics.bass - p.bodyFloor) / range));
    this.body = swell * p.bodyWeight;
    this.drive = 1 - (1 - this.body) * (1 - semantics.punch);
    // Large-area brightness goes through the limiter (G15).
    const limited = this.limiter.limit(timeS, this.drive);
    this.glow = this.enforceLimit ? limited : this.drive;
    return this.glow;
  }

  currentGlow(): number {
    return this.glow;
  }

  /** `drive` is the glow asked for, `glow` the glow drawn (after the safety limiter, unless
   * `limiter` is 0, the dev test with it off, where `held` is what it would have held). */
  status(): Readonly<Record<string, number>> {
    return {
      body: this.body,
      drive: this.drive,
      glow: this.glow,
      flashes: this.limiter.flashesInWindow(),
      held: this.limiter.heldFrames(),
      limiter: this.enforceLimit ? 1 : 0,
    };
  }
}
