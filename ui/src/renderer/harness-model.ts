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
  /** A low-end pulse (a kick or other hit in the sub and bass bands) started on this frame. */
  hit: boolean;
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

/** A glow at least this strong counts as a hit that showed: the smallest low-end pulse
 * (`pulseMin`, Semantics). */
export const HIT_SHOWN_GLOW = SEMANTICS_PARAMS.find((p) => p.key === "pulseMin")?.default ?? 0.6;
/** Frames before the next hit that count as "just before it" when looking for the valley. */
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
  /** Events on the frames shown. `hit` counts the low-end pulses that started, which include
   * the kicks and the other bass hits, minus those inside the dead time of another. */
  events: { kick: number; hit: number; snare: number; hat: number };
  /** Highest glow on the frame of each low-end pulse and the one after it. */
  hitGlow: Spread;
  /** Pulses whose glow stayed under {@link HIT_SHOWN_GLOW}. */
  hitsNotShown: number;
  /** Lowest glow in the last frames before the next pulse. */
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
  const hits = rows.flatMap((r, i) => (r.hit ? [i] : []));

  const hitPeaks = hits.map((i) => Math.max(rows[i]?.glow ?? 0, rows[i + 1]?.glow ?? 0));
  const valleys: number[] = [];
  hits.forEach((k, j) => {
    const next = hits[j + 1];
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
      kick: rows.filter((r) => r.kick).length,
      hit: hits.length,
      snare: rows.filter((r) => r.snare).length,
      hat: rows.filter((r) => r.hatEvent).length,
    },
    hitGlow: spread(hitPeaks),
    hitsNotShown: hitPeaks.filter((g) => g < HIT_SHOWN_GLOW).length,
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
  // K a kick, B another low-end hit (a bass note), S a snare, H a hat.
  const low = row.kick ? "K" : row.hit ? "B" : "";
  const events = `${low}${row.snare ? "S" : ""}${row.hatEvent ? "H" : ""}`;
  return `${row.t.toFixed(3)} s  glow ${row.glow.toFixed(2)}${events === "" ? "" : `  ${events}`}`;
}

/**
 * Index range `[start, end)` of the rows whose time lies in `[fromS, toS]`; null for either
 * means no limit. Rows are in time order. An empty result means nothing lies in the range.
 */
export function windowRange(
  rows: readonly { t: number }[],
  fromS: number | null,
  toS: number | null,
): [number, number] {
  let start = 0;
  while (start < rows.length && fromS !== null && (rows[start]?.t ?? 0) < fromS) start += 1;
  let end = start;
  while (end < rows.length && (toS === null || (rows[end]?.t ?? 0) <= toS)) end += 1;
  return [start, end];
}

/** A round time step (1, 2, 5, 10, ... seconds) that puts about `target` labels on `spanS`. */
export function niceStep(spanS: number, target = 10): number {
  const rough = Math.max(spanS, 1e-9) / Math.max(target, 1);
  const decade = 10 ** Math.floor(Math.log10(rough));
  for (const m of [1, 2, 5, 10]) {
    if (m * decade >= rough) return m * decade;
  }
  return 10 * decade;
}

/** Colour of a 0-1 magnitude on the spectrogram: black, deep blue, magenta, orange, white. */
const HEAT_STOPS: readonly (readonly [number, number, number])[] = [
  [8, 8, 16],
  [40, 30, 120],
  [190, 40, 150],
  [255, 150, 50],
  [255, 250, 220],
];
export function heatColor(value: number): [number, number, number] {
  const v = Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
  const scaled = v * (HEAT_STOPS.length - 1);
  const low = Math.min(HEAT_STOPS.length - 2, Math.floor(scaled));
  const t = scaled - low;
  const a = HEAT_STOPS[low] ?? HEAT_STOPS[0] ?? [0, 0, 0];
  const b = HEAT_STOPS[low + 1] ?? a;
  return [0, 1, 2].map((i) => Math.round((a[i] ?? 0) + ((b[i] ?? 0) - (a[i] ?? 0)) * t)) as [
    number,
    number,
    number,
  ];
}

/** Where the panels of the trace picture go. All share the time axis (left to left + w). */
export interface TraceLayout {
  width: number;
  height: number;
  /** Rows of event ticks (kick, other bass hit, snare, hat), top to bottom, as the y of their
   * centres. */
  eventsY: [number, number, number, number];
  spectrogram: Box;
  bands: Box;
  glow: Box;
  /** Top of the time labels. */
  axisY: number;
  legendY: number;
}

const LAYOUT = {
  left: 56,
  right: 16,
  legend: 12,
  events: 8,
  spectrogram: 180,
  bands: 110,
  glow: 190,
  gap: 14,
  axis: 30,
};

export function traceLayout(width = 1600): TraceLayout {
  const L = LAYOUT;
  const w = width - L.left - L.right;
  const eventsTop = L.legend + 12;
  const spectrogramY = eventsTop + 4 * L.events + 6;
  const bandsY = spectrogramY + L.spectrogram + L.gap;
  const glowY = bandsY + L.bands + L.gap;
  return {
    width,
    height: glowY + L.glow + L.axis,
    eventsY: [eventsTop + 4, eventsTop + 12, eventsTop + 20, eventsTop + 28],
    spectrogram: { x: L.left, y: spectrogramY, w, h: L.spectrogram },
    bands: { x: L.left, y: bandsY, w, h: L.bands },
    glow: { x: L.left, y: glowY, w, h: L.glow },
    axisY: glowY + L.glow,
    legendY: L.legend,
  };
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
