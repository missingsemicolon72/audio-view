import type { FeatureFrame } from "../shared/FeatureFrame";

/** Names of the six bands, lowest first (CLAUDE.md §4.3). */
export const BAND_LABELS = ["sub", "bass", "lmid", "mid", "hmid", "treb"] as const;

/**
 * The level meter spans this range, dBFS. Same as the display range of the analysis
 * (`DspConfig.display_floor_dbfs` and `display_ceiling_dbfs`, docs/tuning-log.md), so the meter
 * and the bands agree.
 */
export const METER_FLOOR_DBFS = -70;
export const METER_CEILING_DBFS = -10;

/** Longest HUD text line, in characters, before it is cut with an ellipsis. The panel is 440 px
 * wide with 10 px padding, and 12 px Consolas is about 6.6 px per character (63 fit). */
export const MAX_LINE_CHARS = 62;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Positions in CSS pixels, relative to the HUD canvas. */
export interface HudLayout {
  width: number;
  height: number;
  /** Baseline of each text line (middle of the line). */
  lineY: number[];
  meter: Rect;
  bands: Rect;
  spectrum: Rect;
  /** Vertical middle of the label row under the bars. */
  labelsY: number;
}

const PAD = 10;
const WIDTH = 440;
const LINE_HEIGHT = 17;
const GAP = 8;
const METER_HEIGHT = 10;
const BARS_HEIGHT = 72;
const LABELS_HEIGHT = 14;
const BAND_BARS_WIDTH = 150;
const BAR_SECTION_GAP = 20;

export function hudLayout(lineCount: number): HudLayout {
  const textHeight = lineCount * LINE_HEIGHT;
  const plotTop = PAD + textHeight + GAP;
  const barsTop = plotTop + METER_HEIGHT + GAP;
  const spectrumX = PAD + BAND_BARS_WIDTH + BAR_SECTION_GAP;
  return {
    width: WIDTH,
    height: barsTop + BARS_HEIGHT + LABELS_HEIGHT + PAD,
    lineY: Array.from({ length: lineCount }, (_, i) => PAD + (i + 0.5) * LINE_HEIGHT),
    meter: { x: PAD, y: plotTop, w: WIDTH - 2 * PAD, h: METER_HEIGHT },
    bands: { x: PAD, y: barsTop, w: BAND_BARS_WIDTH, h: BARS_HEIGHT },
    spectrum: { x: spectrumX, y: barsTop, w: WIDTH - PAD - spectrumX, h: BARS_HEIGHT },
    labelsY: barsTop + BARS_HEIGHT + LABELS_HEIGHT / 2,
  };
}

/**
 * One bar per value, side by side across `area`, growing up from its bottom edge. Values are
 * clamped to 0-1 (anything else, including NaN, draws as 0). `gapFraction` is the share of
 * each slot left empty between bars.
 */
export function barRects(values: readonly number[], area: Rect, gapFraction: number): Rect[] {
  const slot = area.w / Math.max(values.length, 1);
  return values.map((value, i) => {
    const level = Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
    const h = level * area.h;
    return {
      x: area.x + i * slot + (slot * gapFraction) / 2,
      y: area.y + area.h - h,
      w: slot * (1 - gapFraction),
      h,
    };
  });
}

/** Amplitude (0-1 full scale) in dBFS; negative infinity for silence. */
export function toDbfs(amplitude: number): number {
  return amplitude > 0 ? 20 * Math.log10(amplitude) : Number.NEGATIVE_INFINITY;
}

export function formatDbfs(amplitude: number): string {
  const db = toDbfs(amplitude);
  return Number.isFinite(db) ? db.toFixed(1) : "-inf";
}

/** Where an amplitude falls on the level meter, 0 (floor or below) to 1 (ceiling or above). */
export function meterFraction(amplitude: number): number {
  const db = toDbfs(amplitude);
  if (!Number.isFinite(db)) return 0;
  return Math.min(
    1,
    Math.max(0, (db - METER_FLOOR_DBFS) / (METER_CEILING_DBFS - METER_FLOOR_DBFS)),
  );
}

export function truncate(text: string, max: number = MAX_LINE_CHARS): string {
  return text.length <= max ? text : `${text.slice(0, max - 1)}…`;
}

/** The text line about the level and the silent flag of the frame being shown. */
export function levelLine(frame: FeatureFrame | null): string {
  if (frame === null) return "level: no frame";
  const { rms, peak, silent } = frame.level;
  return `level: rms ${formatDbfs(rms)} | peak ${formatDbfs(peak)} dBFS | ${silent ? "SILENT" : "signal"}`;
}

/** Delays between the engine and the picture, in ms; null where they do not apply. */
export interface HudDelay {
  /** The user's visual delay (§4.4). */
  visualMs: number | null;
  /** Hold-back of the jitter buffer. */
  holdMs: number | null;
  /** Age of the frame being shown: now minus its capture time. */
  ageMs: number | null;
}

/** The HUD line with what the Semantics layer (§7.1) hands to the visuals. */
export function semanticsLine(s: {
  bass: number;
  punch: number;
  snareHit: number;
  hat: number;
}): string {
  const f = (value: number): string => value.toFixed(2);
  return `feel: bass ${f(s.bass)} | punch ${f(s.punch)} | snare ${f(s.snareHit)} | hat ${f(s.hat)}`;
}

/** The HUD line counting the drum events (§6.3) that have reached the page. */
export function eventsLine(counts: { kick: number; snare: number; hat: number }): string {
  return `events: kick ${counts.kick} | snare ${counts.snare} | hat ${counts.hat}`;
}

/** The HUD line shown while the audible calibration click track plays. */
export function calibrationLine(info: { periodS: number; amplitude: number }): string {
  return `CALIBRATING: thump every ${info.periodS} s (peak ${info.amplitude.toFixed(2)})`;
}

export function delayLine(delay: HudDelay): string {
  if (delay.visualMs === null) return "delay: n/a (timeline source)";
  const hold = delay.holdMs === null ? "?" : delay.holdMs.toFixed(0);
  const age = delay.ageMs === null ? "-" : delay.ageMs.toFixed(0);
  return `delay: visual ${delay.visualMs.toFixed(0)} ms + hold ${hold} ms | frame age ${age} ms`;
}
