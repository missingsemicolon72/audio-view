import type { FeatureFrame } from "../shared/FeatureFrame";
import { TimelineSource, type FeatureSource } from "./feature-source";
import { BAND_LABELS } from "./hud-model";
import {
  captionOf,
  heatColor,
  niceStep,
  parseFrames,
  sheetLayout,
  stepTimeMs,
  summarizeTrace,
  traceLayout,
  traceX,
  traceY,
  windowRange,
  type Box,
  type TraceFrame,
  type TraceRow,
  type TraceSummary,
} from "./harness-model";
import { PixelProbe } from "./pixel-probe";
import type { SemanticValues } from "./semantics";

/**
 * The page side of the frame harness (`npm --prefix ui run frames`, CLAUDE.md §11.4). The
 * runner (`ui/scripts/frames.mjs`) opens the renderer page in a real browser with `?harness`,
 * hands it the frames of a `viz-cli analyze` file, and steps it one frame at a time with
 * explicit times (a TimelineSource, §4.2). There is no animation loop and no wall clock, so the
 * same file always gives the same pictures. Each step runs the real render loop of `main.ts`.
 *
 * Dev tooling for a plain browser only: `main.ts` never installs it inside the Tauri app. The
 * pictures are of this page, never of the desktop.
 */

export interface HarnessHooks {
  canvas: HTMLCanvasElement;
  gl: WebGL2RenderingContext;
  /** Runs one picture of the render loop at page time `nowMs` (ms). */
  draw(nowMs: number): void;
  /** The frame the last picture showed. */
  shown(): FeatureFrame | null;
  semantics(): SemanticValues;
  /** Whether a low-end pulse started on the last picture. */
  punchStarted(): boolean;
  visualStatus(): Readonly<Record<string, number>>;
  setSource(source: FeatureSource, label: string): void;
}

export interface HarnessResult {
  rows: TraceRow[];
  summary: TraceSummary;
  /** PNG data URLs: the trace plot, and the contact sheet (null if no picture was asked for). */
  tracePng: string;
  sheetPng: string | null;
}

export interface HarnessApi {
  /** Adds the next frames, in order. Returns an error message, or null. */
  add(frames: unknown[]): string | null;
  /** Ends loading and makes the frames the source; returns how many there are. */
  start(label: string): number;
  /** Draws frame `index`; steps must come in order from 0. With `thumbnail` it also keeps a
   * small picture for the contact sheet. */
  step(index: number, thumbnail: boolean): TraceRow;
  /** The trace of all steps so far, its summary and the two PNG pictures. The summary covers
   * every step; `range` only chooses the time span the trace picture shows. */
  finish(range?: TraceRange): HarnessResult;
}

/** The stand-in for the desktop behind the glow; the same colour as in style.css. */
const BACKGROUND = "#1b1b1f";
const THUMB_WIDTH = 320;
const SHEET_COLUMNS = 4;
const FONT = "12px Consolas, monospace";
/** Colours of the six bands, lowest first (the HUD's bars run through the same blues to pinks). */
const BAND_COLORS = ["#4aa3ff", "#7a5cff", "#c05cff", "#ff5cc0", "#ffa05c", "#ffe05c"] as const;
const SERIES = [
  { key: "bass", label: "feel bass", color: "#5aa9ff", width: 1.5 },
  { key: "punch", label: "punch", color: "#ffb347", width: 1.5 },
  { key: "glow", label: "glow", color: "#ff4da6", width: 2.5 },
] as const;
const EVENT_COLORS = {
  kick: "#ff4da6",
  bass: "#ffb0d8",
  snare: "#7fe0a0",
  hat: "#d8d8ff",
} as const;

function context2d(canvas: HTMLCanvasElement): CanvasRenderingContext2D {
  const ctx = canvas.getContext("2d");
  if (ctx === null) throw new Error("no 2D context");
  return ctx;
}

function newCanvas(width: number, height: number): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas;
}

/** The glow canvas as just rendered, shrunk onto the dark stand-in. Must be taken in the same
 * task as the render: the canvas is cleared after it is shown. */
function thumbnailOf(glow: HTMLCanvasElement): HTMLCanvasElement {
  const height = Math.max(1, Math.round((THUMB_WIDTH * glow.height) / Math.max(glow.width, 1)));
  const out = newCanvas(THUMB_WIDTH, height);
  const ctx = context2d(out);
  ctx.fillStyle = BACKGROUND;
  ctx.fillRect(0, 0, out.width, out.height);
  ctx.drawImage(glow, 0, 0, out.width, out.height);
  return out;
}

function drawSheet(thumbs: readonly { picture: HTMLCanvasElement; row: TraceRow }[]): string {
  const first = thumbs[0]?.picture;
  const layout = sheetLayout(
    thumbs.length,
    first?.width ?? THUMB_WIDTH,
    first?.height ?? 1,
    SHEET_COLUMNS,
  );
  const sheet = newCanvas(layout.width, layout.height);
  const ctx = context2d(sheet);
  ctx.fillStyle = "#101014";
  ctx.fillRect(0, 0, sheet.width, sheet.height);
  ctx.font = FONT;
  ctx.textBaseline = "middle";
  thumbs.forEach(({ picture, row }, i) => {
    const cell = layout.cells[i];
    if (cell === undefined) return;
    ctx.drawImage(picture, cell.x, cell.y, cell.w, cell.h);
    ctx.fillStyle = "#c8c8d0";
    ctx.fillText(captionOf(row), cell.x + 2, cell.y + cell.h + layout.captionH / 2);
  });
  return sheet.toDataURL("image/png");
}

/** Time span of the trace picture, seconds; null for either end means the file's own. */
export interface TraceRange {
  fromS: number | null;
  toS: number | null;
}

/**
 * The trace over time, in panels that share one time axis: a spectrogram of the features (low
 * frequencies at the bottom, so a kick is a bright patch at the bottom), the six band levels,
 * and below them bass, punch and glow. Drum events are ticks along the top, and each kick has a
 * faint guide line down through the panels, so it can be checked by eye whether the glow and
 * the low-frequency patches line up with the kicks the analysis found.
 */
function drawTrace(
  rows: readonly TraceRow[],
  frames: readonly FeatureFrame[],
  range: TraceRange,
): string {
  const layout = traceLayout();
  const canvas = newCanvas(layout.width, layout.height);
  const ctx = context2d(canvas);
  ctx.fillStyle = BACKGROUND;
  ctx.fillRect(0, 0, layout.width, layout.height);
  let [start, end] = windowRange(rows, range.fromS, range.toS);
  if (end <= start) [start, end] = [0, rows.length];
  const shown = rows.slice(start, end);
  const first = shown[0];
  const last = shown[shown.length - 1];
  if (first === undefined || last === undefined) return canvas.toDataURL("image/png");

  const timeFrame = (plot: Box): TraceFrame => ({ plot, startS: first.t, endS: last.t });
  const spectrogram = timeFrame(layout.spectrogram);
  const bands = timeFrame(layout.bands);
  const glow = timeFrame(layout.glow);
  ctx.font = FONT;
  ctx.textBaseline = "middle";

  // Spectrogram: one column per frame, the bitmap shifted half a column so that a frame's
  // column is centred on the frame's time, where its ticks and guides are.
  const columns = shown.length;
  const bins = frames[start]?.spectrum.length ?? 64;
  const bitmap = newCanvas(columns, bins);
  const bitmapCtx = context2d(bitmap);
  const image = bitmapCtx.createImageData(columns, bins);
  for (let c = 0; c < columns; c++) {
    const spectrum = frames[start + c]?.spectrum ?? [];
    for (let k = 0; k < bins; k++) {
      const [r, g, b] = heatColor(spectrum[k] ?? 0);
      const at = ((bins - 1 - k) * columns + c) * 4;
      image.data[at] = r;
      image.data[at + 1] = g;
      image.data[at + 2] = b;
      image.data[at + 3] = 255;
    }
  }
  bitmapCtx.putImageData(image, 0, 0);
  const columnW = columns > 1 ? spectrogram.plot.w / (columns - 1) : spectrogram.plot.w;
  ctx.save();
  ctx.beginPath();
  ctx.rect(spectrogram.plot.x, spectrogram.plot.y, spectrogram.plot.w, spectrogram.plot.h);
  ctx.clip();
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(
    bitmap,
    spectrogram.plot.x - columnW / 2,
    spectrogram.plot.y,
    columnW * columns,
    spectrogram.plot.h,
  );
  ctx.restore();

  // Silent stretches, shaded on the glow panel.
  ctx.fillStyle = "rgba(255, 255, 255, 0.06)";
  shown.forEach((row, i) => {
    if (!row.silent) return;
    const x0 = traceX(glow, row.t);
    const x1 = traceX(glow, shown[i + 1]?.t ?? row.t);
    ctx.fillRect(x0, glow.plot.y, Math.max(1, x1 - x0), glow.plot.h);
  });

  // Frames and value grids (0, 0.5, 1) of the bands and glow panels.
  ctx.lineWidth = 1;
  ctx.textAlign = "right";
  for (const panel of [spectrogram, bands, glow]) {
    ctx.strokeStyle = "rgba(255, 255, 255, 0.25)";
    ctx.strokeRect(panel.plot.x + 0.5, panel.plot.y + 0.5, panel.plot.w, panel.plot.h);
  }
  ctx.fillStyle = "#9a9aa8";
  for (const panel of [bands, glow]) {
    ctx.strokeStyle = "rgba(255, 255, 255, 0.12)";
    for (const value of [0, 0.5, 1]) {
      const y = Math.round(traceY(panel, value)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(panel.plot.x, y);
      ctx.lineTo(panel.plot.x + panel.plot.w, y);
      ctx.stroke();
      ctx.fillText(value.toFixed(1), panel.plot.x - 6, y);
    }
  }
  ctx.fillText("16k", spectrogram.plot.x - 6, spectrogram.plot.y + 7);
  ctx.fillText("25 Hz", spectrogram.plot.x - 6, spectrogram.plot.y + spectrogram.plot.h - 7);

  // Time axis.
  const step = niceStep(last.t - first.t);
  ctx.textAlign = "center";
  ctx.strokeStyle = "rgba(255, 255, 255, 0.25)";
  ctx.fillStyle = "#9a9aa8";
  for (let s = Math.ceil(first.t / step) * step; s <= last.t + 1e-9; s += step) {
    const x = Math.round(traceX(glow, s)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(x, layout.axisY);
    ctx.lineTo(x, layout.axisY + 4);
    ctx.stroke();
    ctx.fillText(`${Number(s.toFixed(3))}s`, x, layout.axisY + 16);
  }

  // Guides through all three panels at every low-end pulse that started.
  ctx.strokeStyle = "rgba(255, 77, 166, 0.3)";
  for (const row of shown) {
    if (!row.hit) continue;
    const x = Math.round(traceX(glow, row.t)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(x, layout.spectrogram.y);
    ctx.lineTo(x, layout.glow.y + layout.glow.h);
    ctx.stroke();
  }

  // Band levels: sub and bass heavier, because they are what a kick is.
  BAND_COLORS.forEach((color, k) => {
    ctx.strokeStyle = color;
    ctx.lineWidth = k < 2 ? 1.8 : 1;
    ctx.beginPath();
    shown.forEach((row, i) => {
      const x = traceX(bands, row.t);
      const y = traceY(bands, frames[start + i]?.bands[k] ?? 0);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  });

  // Bass, punch and glow.
  for (const series of SERIES) {
    ctx.strokeStyle = series.color;
    ctx.lineWidth = series.width;
    ctx.beginPath();
    shown.forEach((row, i) => {
      const x = traceX(glow, row.t);
      const y = traceY(glow, row[series.key]);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  }

  // Drum events as ticks above the spectrogram, and the legend.
  ctx.lineWidth = 1.5;
  const tickRows = [
    { kind: "kick", on: (r: TraceRow) => r.kick },
    { kind: "bass", on: (r: TraceRow) => r.hit && !r.kick },
    { kind: "snare", on: (r: TraceRow) => r.snare },
    { kind: "hat", on: (r: TraceRow) => r.hatEvent },
  ] as const;
  tickRows.forEach((tick, i) => {
    ctx.strokeStyle = EVENT_COLORS[tick.kind];
    const y = layout.eventsY[i] ?? 0;
    for (const row of shown) {
      if (!tick.on(row)) continue;
      const x = Math.round(traceX(spectrogram, row.t)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, y - 3);
      ctx.lineTo(x, y + 3);
      ctx.stroke();
    }
  });
  ctx.textAlign = "left";
  let legendX = layout.spectrogram.x;
  const legend: [string, string][] = [
    ...BAND_LABELS.map((name, k): [string, string] => [name, BAND_COLORS[k] ?? "#fff"]),
    ...SERIES.map((s): [string, string] => [s.label, s.color]),
    ["kick", EVENT_COLORS.kick],
    ["bass hit", EVENT_COLORS.bass],
    ["snare", EVENT_COLORS.snare],
    ["hat", EVENT_COLORS.hat],
    ["(guides: low-end pulses)", "#9a9aa8"],
  ];
  for (const [label, color] of legend) {
    ctx.fillStyle = color;
    ctx.fillText(label, legendX, layout.legendY);
    legendX += label.length * 7.4 + 18;
  }
  return canvas.toDataURL("image/png");
}

/** Installs the harness on `target` (the window) as `__audioviewHarness`. */
export function installHarness(hooks: HarnessHooks, target: object = window): HarnessApi {
  const loaded: FeatureFrame[] = [];
  const rows: TraceRow[] = [];
  const thumbs: { picture: HTMLCanvasElement; row: TraceRow }[] = [];
  const probe = new PixelProbe(0, Number.MAX_SAFE_INTEGER);
  let nextIndex = 0;

  const api: HarnessApi = {
    add(frames) {
      const tail = loaded[loaded.length - 1];
      const parsed = parseFrames(tail === undefined ? frames : [tail, ...frames]);
      if ("error" in parsed) return parsed.error;
      loaded.push(...(tail === undefined ? parsed.frames : parsed.frames.slice(1)));
      return null;
    },

    start(label) {
      const last = loaded[loaded.length - 1];
      if (last === undefined) throw new Error("no frames were loaded");
      // A second of slack: the stepping never reaches the end of the loop.
      hooks.setSource(new TimelineSource(loaded, last.t + 1), label);
      return loaded.length;
    },

    step(index, thumbnail) {
      if (index !== nextIndex) {
        throw new Error(`step ${index} is out of order: the next one is ${nextIndex}`);
      }
      const frame = loaded[index];
      if (frame === undefined) throw new Error(`there is no frame ${index}`);
      nextIndex += 1;

      const nowMs = stepTimeMs(frame);
      hooks.draw(nowMs);
      const shown = hooks.shown();
      if (shown === null || shown.seq !== frame.seq) {
        throw new Error(
          `frame ${index} (seq ${frame.seq}) was stepped to, but the page showed ${shown?.seq ?? "nothing"}`,
        );
      }
      const status = hooks.visualStatus();
      // Reads back what was drawn: in the same task as the render, before the canvas clears.
      probe.sample(hooks.gl, nowMs, status);
      const feel = hooks.semantics();
      const row: TraceRow = {
        seq: frame.seq,
        t: frame.t,
        silent: frame.level.silent,
        kick: shown.onset.kick,
        snare: shown.onset.snare,
        hatEvent: shown.onset.hat,
        hit: hooks.punchStarted(),
        bass: feel.bass,
        punch: feel.punch,
        snareHit: feel.snareHit,
        hat: feel.hat,
        body: status.body ?? 0,
        drive: status.drive ?? 0,
        glow: status.glow ?? 0,
        held: status.held ?? 0,
        flashes: status.flashes ?? 0,
        alpha: probe.samples[probe.samples.length - 1]?.meanAlpha ?? 0,
      };
      rows.push(row);
      if (thumbnail) thumbs.push({ picture: thumbnailOf(hooks.canvas), row });
      return row;
    },

    finish(range = { fromS: null, toS: null }) {
      return {
        rows,
        summary: summarizeTrace(rows),
        tracePng: drawTrace(rows, loaded, range),
        sheetPng: thumbs.length === 0 ? null : drawSheet(thumbs),
      };
    },
  };
  Reflect.set(target, "__audioviewHarness", api);
  return api;
}
