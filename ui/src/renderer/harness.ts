import type { FeatureFrame } from "../shared/FeatureFrame";
import { TimelineSource, type FeatureSource } from "./feature-source";
import {
  captionOf,
  parseFrames,
  sheetLayout,
  stepTimeMs,
  summarizeTrace,
  traceX,
  traceY,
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
  /** The trace of all steps so far, its summary and the two PNG pictures. */
  finish(): HarnessResult;
}

/** The stand-in for the desktop behind the glow; the same colour as in style.css. */
const BACKGROUND = "#1b1b1f";
const THUMB_WIDTH = 320;
const SHEET_COLUMNS = 4;
const TRACE_SIZE = { width: 1600, height: 420 };
const TRACE_MARGIN = { left: 48, right: 16, top: 46, bottom: 30 };
const FONT = "12px Consolas, monospace";
const SERIES = [
  { key: "bass", label: "bass", color: "#5aa9ff", width: 1.5 },
  { key: "punch", label: "punch", color: "#ffb347", width: 1.5 },
  { key: "glow", label: "glow", color: "#ff4da6", width: 2.5 },
] as const;
const EVENT_COLORS = { kick: "#ff4da6", snare: "#7fe0a0", hat: "#d8d8ff" } as const;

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

/** The trace over time: bass, punch and glow as lines, the drum events as ticks along the top,
 * silent stretches shaded. */
function drawTrace(rows: readonly TraceRow[]): string {
  const { width, height } = TRACE_SIZE;
  const canvas = newCanvas(width, height);
  const ctx = context2d(canvas);
  ctx.fillStyle = BACKGROUND;
  ctx.fillRect(0, 0, width, height);
  const first = rows[0];
  const last = rows[rows.length - 1];
  if (first === undefined || last === undefined) return canvas.toDataURL("image/png");

  const frame: TraceFrame = {
    plot: {
      x: TRACE_MARGIN.left,
      y: TRACE_MARGIN.top,
      w: width - TRACE_MARGIN.left - TRACE_MARGIN.right,
      h: height - TRACE_MARGIN.top - TRACE_MARGIN.bottom,
    },
    startS: first.t,
    endS: last.t,
  };
  ctx.font = FONT;
  ctx.textBaseline = "middle";

  // Silent stretches.
  ctx.fillStyle = "rgba(255, 255, 255, 0.06)";
  rows.forEach((row, i) => {
    if (!row.silent) return;
    const x0 = traceX(frame, row.t);
    const x1 = traceX(frame, rows[i + 1]?.t ?? row.t);
    ctx.fillRect(x0, frame.plot.y, Math.max(1, x1 - x0), frame.plot.h);
  });

  // Value grid (0, 0.5, 1) and time labels (every second).
  ctx.strokeStyle = "rgba(255, 255, 255, 0.15)";
  ctx.fillStyle = "#9a9aa8";
  ctx.lineWidth = 1;
  ctx.textAlign = "right";
  for (const value of [0, 0.5, 1]) {
    const y = Math.round(traceY(frame, value)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(frame.plot.x, y);
    ctx.lineTo(frame.plot.x + frame.plot.w, y);
    ctx.stroke();
    ctx.fillText(value.toFixed(1), frame.plot.x - 6, y);
  }
  ctx.textAlign = "center";
  for (let s = Math.ceil(first.t); s <= last.t; s++) {
    const x = Math.round(traceX(frame, s)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(x, frame.plot.y + frame.plot.h);
    ctx.lineTo(x, frame.plot.y + frame.plot.h + 4);
    ctx.stroke();
    ctx.fillText(`${s}s`, x, frame.plot.y + frame.plot.h + 16);
  }

  // Lines.
  for (const series of SERIES) {
    ctx.strokeStyle = series.color;
    ctx.lineWidth = series.width;
    ctx.beginPath();
    rows.forEach((row, i) => {
      const x = traceX(frame, row.t);
      const y = traceY(frame, row[series.key]);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  }

  // Drum events as ticks above the plot, and the legend.
  ctx.lineWidth = 1.5;
  const tickRows = [
    { kind: "kick", y: 22, on: (r: TraceRow) => r.kick },
    { kind: "snare", y: 30, on: (r: TraceRow) => r.snare },
    { kind: "hat", y: 38, on: (r: TraceRow) => r.hatEvent },
  ] as const;
  for (const tick of tickRows) {
    ctx.strokeStyle = EVENT_COLORS[tick.kind];
    for (const row of rows) {
      if (!tick.on(row)) continue;
      const x = Math.round(traceX(frame, row.t)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, tick.y - 3);
      ctx.lineTo(x, tick.y + 3);
      ctx.stroke();
    }
  }
  ctx.textAlign = "left";
  let legendX = frame.plot.x + 8;
  for (const series of SERIES) {
    ctx.fillStyle = series.color;
    ctx.fillText(series.label, legendX, 10);
    legendX += 70;
  }
  for (const kind of ["kick", "snare", "hat"] as const) {
    ctx.fillStyle = EVENT_COLORS[kind];
    ctx.fillText(`${kind} events`, legendX, 10);
    legendX += 110;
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

    finish() {
      return {
        rows,
        summary: summarizeTrace(rows),
        tracePng: drawTrace(rows),
        sheetPng: thumbs.length === 0 ? null : drawSheet(thumbs),
      };
    },
  };
  Reflect.set(target, "__audioviewHarness", api);
  return api;
}
