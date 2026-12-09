import type { FeatureFrame } from "../shared/FeatureFrame";
import { isFeatureFrame } from "./live-frames";
import { correlation } from "./pixel-probe";
import { SEMANTICS_PARAMS } from "./semantics";

/**
 * The pure parts of the frame harness (`npm run frames`, CLAUDE.md §11.4): checking the frames
 * it is given, what one picture of the trace records, how a run is summed up, and where things
 * go on the contact sheet and the trace plot. The page and browser parts are in `harness.ts`.
 */

/** Added to a frame's capture time to make the page time at which it is shown, seconds, so
 * that rounding in `t * 1000 / 1000` cannot pick the frame before it. Frames are 16.7 ms apart. */
export const STEP_EPSILON_S = 0.0005;

/** Page time, ms, at which `frame` is shown when stepping explicitly. */
export function stepTimeMs(frame: FeatureFrame): number {
  return (frame.t + STEP_EPSILON_S) * 1000;
}

/** Checks frames from a features file; the error names the first one that is wrong. */
export function parseFrames(value: unknown): { frames: FeatureFrame[] } | { error: string } {
  if (!Array.isArray(value)) return { error: "frames must be a list" };
  const frames: FeatureFrame[] = [];
  let previousT = Number.NEGATIVE_INFINITY;
  for (const [i, item] of value.entries()) {
    if (!isFeatureFrame(item)) {
      return { error: `frame ${i} is not a FeatureFrame of the supported schema version` };
    }
    if (item.t <= previousT + STEP_EPSILON_S * 2) {
      return { error: `frame ${i} (t ${item.t}) is not later than the one before it` };
    }
    previousT = item.t;
    frames.push(item);
  }
  return { frames };
}

/** What one picture of the run recorded: the frame shown, what the Semantics layer and the
 * visual made of it, and what really reached the canvas. */
export interface TraceRow {
  seq: number;
  t: number;
  silent: boolean;
  /** Drum events on the frame shown. */
  kick: boolean;
  snare: boolean;
  hatEvent: boolean;
  /** Semantics values (§7.1). */
  bass: number;
  punch: number;
  snareHit: number;
  hat: number;
  /** The visual's numbers: the body, the glow asked for, the glow after the safety limiter. */
  body: number;
  drive: number;
  glow: number;
  /** Frames the limiter has held back so far, and flashes in its last second. */
  held: number;
  flashes: number;
  /** Mean alpha of the canvas's middle column, 0-1: what was really drawn. */
  alpha: number;
}

/** A glow at least this strong counts as a kick that showed: the smallest kick pulse
 * (`pulseMin`, Semantics). */
export const KICK_SHOWN_GLOW = SEMANTICS_PARAMS.find((p) => p.key === "pulseMin")?.default ?? 0.6;
/** Frames before the next kick that count as "just before it" when looking for the valley. */
const VALLEY_FRAMES = 5;
/** Silent frames in a row after which the picture must be exactly dark: the pulse and the body
 * have faded (about 1.1 s) and the limiter's one-second window has passed. */
export const SILENCE_SETTLE_FRAMES = 120;

export interface Spread {
  count: number;
  min: number;
  median: number;
  max: number;
}

export interface TraceSummary {
  frames: number;
  seconds: number;
  silentFrames: number;
  events: { kick: number; snare: number; hat: number };
  /** Highest glow on the frame of each kick and the one after it. */
  kickGlow: Spread;
  /** Kicks whose glow stayed under {@link KICK_SHOWN_GLOW}. */
  kicksNotShown: number;
  /** Lowest glow in the last frames before the next kick. */
  valleyGlow: Spread;
  glow: { mean: number; max: number; fractionAbove90: number };
  /** Silent frames after {@link SILENCE_SETTLE_FRAMES} in a row, and the most alpha any of them
   * drew (0 means silence was dark). */
  settledSilentFrames: number;
  settledSilentMaxAlpha: number;
  /** The most alpha drawn while the glow was exactly 0 (0 means nothing is drawn for 0). */
  idleMaxAlpha: number;
  /** Pearson correlation of the glow with the alpha drawn (1: the picture follows the glow). */
  glowToAlpha: number;
  limiter: { heldFrames: number; mostFlashes: number };
}

function median(sorted: readonly number[]): number {
  const n = sorted.length;
  if (n === 0) return 0;
  const middle = Math.floor(n / 2);
  return n % 2 === 1
    ? (sorted[middle] ?? 0)
    : ((sorted[middle - 1] ?? 0) + (sorted[middle] ?? 0)) / 2;
}

function spread(values: readonly number[]): Spread {
  const sorted = [...values].sort((a, b) => a - b);
  return {
    count: sorted.length,
    min: sorted[0] ?? 0,
    median: median(sorted),
    max: sorted[sorted.length - 1] ?? 0,
  };
}

/** Sums up a run, in time order, so it can be read as numbers as well as pictures. */
export function summarizeTrace(rows: readonly TraceRow[]): TraceSummary {
  const first = rows[0];
  const last = rows[rows.length - 1];
  const kicks = rows.flatMap((r, i) => (r.kick ? [i] : []));

  const kickPeaks = kicks.map((i) => Math.max(rows[i]?.glow ?? 0, rows[i + 1]?.glow ?? 0));
  const valleys: number[] = [];
  kicks.forEach((k, j) => {
    const next = kicks[j + 1];
    if (next === undefined) return;
    const window = rows.slice(Math.max(k + 1, next - VALLEY_FRAMES), next);
    if (window.length > 0) valleys.push(Math.min(...window.map((r) => r.glow)));
  });

  let silentRun = 0;
  let settledSilentFrames = 0;
  let settledSilentMaxAlpha = 0;
  for (const r of rows) {
    silentRun = r.silent ? silentRun + 1 : 0;
    if (silentRun >= SILENCE_SETTLE_FRAMES) {
      settledSilentFrames += 1;
      settledSilentMaxAlpha = Math.max(settledSilentMaxAlpha, r.alpha);
    }
  }

  const glows = rows.map((r) => r.glow);
  return {
    frames: rows.length,
    seconds: first === undefined || last === undefined ? 0 : last.t - first.t,
    silentFrames: rows.filter((r) => r.silent).length,
    events: {
      kick: kicks.length,
      snare: rows.filter((r) => r.snare).length,
      hat: rows.filter((r) => r.hatEvent).length,
    },
    kickGlow: spread(kickPeaks),
    kicksNotShown: kickPeaks.filter((g) => g < KICK_SHOWN_GLOW).length,
    valleyGlow: spread(valleys),
    glow: {
      mean: glows.length === 0 ? 0 : glows.reduce((a, b) => a + b, 0) / glows.length,
      max: glows.length === 0 ? 0 : Math.max(...glows),
      fractionAbove90: glows.length === 0 ? 0 : glows.filter((g) => g > 0.9).length / glows.length,
    },
    settledSilentFrames,
    settledSilentMaxAlpha,
    idleMaxAlpha: rows.filter((r) => r.glow === 0).reduce((m, r) => Math.max(m, r.alpha), 0),
    glowToAlpha: correlation(
      glows,
      rows.map((r) => r.alpha),
    ),
    limiter: {
      heldFrames: last?.held ?? 0,
      mostFlashes: rows.reduce((m, r) => Math.max(m, r.flashes), 0),
    },
  };
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SheetLayout {
  width: number;
  height: number;
  /** Where each picture goes, in order. */
  cells: Box[];
  /** Height of the caption under each picture. */
  captionH: number;
}

const SHEET_PAD = 6;
const SHEET_CAPTION = 16;

/** Pictures of `cellW` x `cellH`, `columns` across, each with a caption underneath. */
export function sheetLayout(
  count: number,
  cellW: number,
  cellH: number,
  columns: number,
): SheetLayout {
  const cols = Math.max(1, Math.min(columns, count));
  const rows = Math.max(1, Math.ceil(count / cols));
  const rowH = cellH + SHEET_CAPTION + SHEET_PAD;
  return {
    width: SHEET_PAD + cols * (cellW + SHEET_PAD),
    height: SHEET_PAD + rows * rowH,
    captionH: SHEET_CAPTION,
    cells: Array.from({ length: count }, (_, i) => ({
      x: SHEET_PAD + (i % cols) * (cellW + SHEET_PAD),
      y: SHEET_PAD + Math.floor(i / cols) * rowH,
      w: cellW,
      h: cellH,
    })),
  };
}

/** Caption of one picture on the contact sheet. */
export function captionOf(row: TraceRow): string {
  const events = `${row.kick ? "K" : ""}${row.snare ? "S" : ""}${row.hatEvent ? "H" : ""}`;
  return `${row.t.toFixed(3)} s  glow ${row.glow.toFixed(2)}${events === "" ? "" : `  ${events}`}`;
}

/** The plot area of the trace picture and the time span it covers. */
export interface TraceFrame {
  plot: Box;
  startS: number;
  endS: number;
}

export function traceX(frame: TraceFrame, t: number): number {
  const span = Math.max(frame.endS - frame.startS, 1e-9);
  return frame.plot.x + ((t - frame.startS) / span) * frame.plot.w;
}

/** Vertical position of a 0-1 value; 0 at the bottom of the plot, 1 at the top. */
export function traceY(frame: TraceFrame, value: number): number {
  const v = Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
  return frame.plot.y + (1 - v) * frame.plot.h;
}
