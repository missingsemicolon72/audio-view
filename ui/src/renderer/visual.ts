import type { FeatureFrame } from "../shared/FeatureFrame";
import type { SemanticValues } from "./semantics";

/** One tunable of a visual (G10), as the control window will offer it. */
export interface ParamSpec<K extends string = string> {
  readonly key: K;
  readonly label: string;
  /** Unit shown next to the value, for example "ms" or "fraction of height". */
  readonly unit: string;
  readonly min: number;
  readonly max: number;
  readonly default: number;
}

/** The default value of every parameter, by key. */
export function defaults<K extends string>(specs: readonly ParamSpec<K>[]): Record<K, number> {
  return Object.fromEntries(specs.map((s) => [s.key, s.default])) as Record<K, number>;
}

/**
 * A renderer visual (CLAUDE.md §7.1). Visuals read the Semantics values; the raw frame is there
 * only for classic spectrum and scope visuals.
 */
export interface Visual {
  readonly name: string;
  readonly params: readonly ParamSpec[];
  init(gl: WebGL2RenderingContext): void;
  /** Canvas size in device pixels, and device pixels per CSS pixel. */
  resize(width: number, height: number, dpr: number): void;
  /**
   * @param dt seconds since the previous update (frame-rate independence)
   * @param timeS page time, seconds, monotonic
   * @param semantics the smoothed values for this moment (§7.1)
   * @param frame the frame being shown, or null when there is none (treated as silence)
   */
  update(dt: number, timeS: number, semantics: SemanticValues, frame: FeatureFrame | null): void;
  render(gl: WebGL2RenderingContext): void;
  dispose(gl: WebGL2RenderingContext): void;
  /** Named numbers for the HUD, the run report and the pixel probe. */
  status(): Readonly<Record<string, number>>;
}
