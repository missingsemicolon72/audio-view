import type { FeatureFrame } from "../shared/FeatureFrame";
import { follow } from "./envelope";
import { defaults, type ParamSpec } from "./visual";

/**
 * The Semantics layer (CLAUDE.md §7.1): turns FeatureFrames into a few smoothed 0-1 values that
 * say what a listener feels, so visuals do not read raw bands. This is the M2 set: the bass
 * level and the three drum pulses. The others in §7.1 (beatPulse, tension, release, brightness,
 * hue, noteFlash, calm) wait for the analysis features they come from.
 *
 * Levels follow with an attack and a release; pulses jump to their height on the frame of the
 * event and then fade. Everything uses `dt`, so the values look the same at 30, 60 or 144 fps.
 */

/** Tunables of the Semantics layer (G10); see docs/tuning-log.md. */
export const SEMANTICS_PARAMS = [
  { key: "bassAttackMs", label: "Bass attack", unit: "ms", min: 0, max: 200, default: 15 },
  { key: "bassReleaseMs", label: "Bass release", unit: "ms", min: 10, max: 2000, default: 180 },
  { key: "punchReleaseMs", label: "Bass pulse fade", unit: "ms", min: 20, max: 1000, default: 150 },
  {
    key: "punchRefractoryMs",
    label: "Bass pulse dead time",
    unit: "ms (a hit this soon after the last one is the same hit)",
    min: 0,
    max: 500,
    default: 100,
  },
  {
    key: "snareReleaseMs",
    label: "Snare pulse fade",
    unit: "ms",
    min: 20,
    max: 1000,
    default: 120,
  },
  { key: "hatReleaseMs", label: "Hat pulse fade", unit: "ms", min: 20, max: 1000, default: 60 },
  {
    key: "pulseMin",
    label: "Smallest pulse",
    unit: "0-1 (height of a pulse for the weakest detected hit)",
    min: 0,
    max: 1,
    default: 0.6,
  },
] as const satisfies readonly ParamSpec[];

export type SemanticsParams = Record<(typeof SEMANTICS_PARAMS)[number]["key"], number>;

/** What visuals read. All 0 to 1. */
export interface SemanticValues {
  /**
   * Bass level compared with that band's own long-term level, smoothed: 0 is silence, 0.5 the
   * usual level (the AGC's reference, `DspConfig.agc_reference_level`), 1 much louder than
   * usual. The louder of the sub and bass bands, because a kick's fundamental sits on their
   * border (40-100 Hz).
   */
  readonly bass: number;
  /** Low-end pulse: jumps to 0.6-1 on a kick or other hit in the sub and bass bands (height by
   * its strength, see {@link lowEndHit}), then fades. */
  readonly punch: number;
  /** Snare pulse, same shape. */
  readonly snareHit: number;
  /** Hi-hat pulse, same shape and a shorter fade. */
  readonly hat: number;
}

/** Bands (indexes into `bands` and `bandOnset`) the drum detectors listen to: the same as in
 * `viz-dsp` `onset.rs`. A kick lives in sub and bass, a snare shows in the mid band, a hat in
 * the treble. */
const KICK_BANDS = [0, 1] as const;
/** The first band above the bass: an onset here or higher means the hit is not low-end only. */
const FIRST_HIGHER_BAND = 2;
const SNARE_BAND = 3;
const HAT_BAND = 5;

/** Below this a value counts as off and is set to exactly 0, so silence draws nothing. At the
 * default opacity of the bass glow it is under half a step of an 8-bit colour channel. */
const OFF_BELOW = 0.002;

const ms = (value: number): number => value / 1000;
const snap = (value: number): number => (value < OFF_BELOW ? 0 : value);

/** Height of a pulse for an onset of `strength` (0-1): `min` for the weakest, 1 for the
 * strongest, so every detected hit shows and strong ones show more. */
function pulseHeight(strength: number, min: number): number {
  return min + (1 - min) * Math.min(1, Math.max(0, strength));
}

/**
 * Strength (0-1) of a low-end hit on this frame, 0 if there is none: an onset in the sub or bass
 * band that is either a kick or stands alone, with no onset in any higher band. That takes in
 * kick drums, and also bass notes and 808s, which the kick rule (it wants a steep spectral tilt)
 * rejects in a dense mix: on "Laung Gawacha" it called 191 kicks while 451 more bass-only
 * onsets, as strong as the kicks, went unseen (docs/tuning-log.md). It leaves out claps and
 * snares whose body splashes into the bass band.
 */
export function lowEndHit(frame: FeatureFrame): number {
  const strength = Math.max(
    frame.bandOnset[KICK_BANDS[0]] ?? 0,
    frame.bandOnset[KICK_BANDS[1]] ?? 0,
  );
  if (strength <= 0) return 0;
  if (frame.onset.kick) return strength;
  return frame.bandOnset.some((s, band) => band >= FIRST_HIGHER_BAND && s > 0) ? 0 : strength;
}

export class Semantics {
  private bass = 0;
  private punch = 0;
  private snareHit = 0;
  private hat = 0;
  /** `seq` of the frame whose events were last used: a frame shown again is not a new hit. */
  private lastSeq: number | null = null;
  /** Seconds since the last low-end pulse started. */
  private sincePunchS = Number.POSITIVE_INFINITY;
  private started = false;

  constructor(readonly params: SemanticsParams = defaults(SEMANTICS_PARAMS)) {}

  /**
   * Advances by `dt` seconds and returns the values to draw with.
   * @param frame the frame being shown, or null for none (treated as silence). Show the same
   * frame twice and its events count once.
   */
  update(dt: number, frame: FeatureFrame | null): SemanticValues {
    const p = this.params;
    const live = frame !== null && !frame.level.silent;
    const bassNow = live
      ? Math.max(frame.bands[KICK_BANDS[0]] ?? 0, frame.bands[KICK_BANDS[1]] ?? 0)
      : 0;
    this.bass = snap(follow(this.bass, bassNow, dt, ms(p.bassAttackMs), ms(p.bassReleaseMs)));

    // Pulses fade first, so a hit on this frame shows at its full height.
    this.punch = follow(this.punch, 0, dt, 0, ms(p.punchReleaseMs));
    this.snareHit = follow(this.snareHit, 0, dt, 0, ms(p.snareReleaseMs));
    this.hat = follow(this.hat, 0, dt, 0, ms(p.hatReleaseMs));
    this.sincePunchS += dt;
    this.started = false;
    if (frame !== null && frame.seq !== this.lastSeq) {
      const strength = (band: number): number => frame.bandOnset[band] ?? 0;
      // A kick's pitch falls from the bass band into the sub band, so one hit can show as two
      // band onsets about 55 ms apart: within the dead time it is the same hit.
      const low = lowEndHit(frame);
      if (low > 0 && this.sincePunchS >= ms(p.punchRefractoryMs)) {
        this.punch = Math.max(this.punch, pulseHeight(low, p.pulseMin));
        this.sincePunchS = 0;
        this.started = true;
      }
      if (frame.onset.snare) {
        this.snareHit = Math.max(this.snareHit, pulseHeight(strength(SNARE_BAND), p.pulseMin));
      }
      if (frame.onset.hat) {
        this.hat = Math.max(this.hat, pulseHeight(strength(HAT_BAND), p.pulseMin));
      }
    }
    if (frame !== null) this.lastSeq = frame.seq;
    this.punch = snap(this.punch);
    this.snareHit = snap(this.snareHit);
    this.hat = snap(this.hat);
    return this.values();
  }

  /** Whether a low-end pulse started on the last `update` (for the harness and tests). */
  punchStarted(): boolean {
    return this.started;
  }

  /** The values as of the last `update`. */
  values(): SemanticValues {
    return { bass: this.bass, punch: this.punch, snareHit: this.snareHit, hat: this.hat };
  }
}
