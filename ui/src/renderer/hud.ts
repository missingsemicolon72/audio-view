import type { FeatureFrame } from "../shared/FeatureFrame";
import { BAND_LABELS, barRects, hudLayout, meterFraction, type Rect } from "./hud-model";

/** What the HUD shows: text lines, and the frame whose bands, spectrum and level are plotted. */
export interface HudView {
  lines: readonly string[];
  frame: FeatureFrame | null;
}

/** The parts of a 2D canvas context that `drawHud` uses, so tests can record the calls. */
export interface PlotContext {
  fillStyle: string | CanvasGradient | CanvasPattern;
  font: string;
  textAlign: CanvasTextAlign;
  textBaseline: CanvasTextBaseline;
  clearRect(x: number, y: number, w: number, h: number): void;
  fillRect(x: number, y: number, w: number, h: number): void;
  fillText(text: string, x: number, y: number): void;
}

const TEXT_FONT = "12px Consolas, monospace";
const LABEL_FONT = "9px Consolas, monospace";
const TEXT_COLOR = "#ffffff";
const LABEL_COLOR = "rgba(255, 255, 255, 0.65)";
const TRACK_COLOR = "rgba(255, 255, 255, 0.14)";
const METER_COLOR = "#4ade80";
const SILENT_COLOR = "#fbbf24";
const PEAK_COLOR = "#ffffff";
/** Share of each bar slot left empty, bands and spectrum. */
const BAND_GAP = 0.2;
const SPECTRUM_GAP = 0.25;
/** Hue range of the band bars and the spectrum, degrees (cool to warm, low to high). */
const HUE_LOW = 210;
const HUE_HIGH = 330;
const PEAK_MARKER_WIDTH = 2;

function fillRects(ctx: PlotContext, rects: readonly Rect[], color: (i: number) => string): void {
  rects.forEach((r, i) => {
    if (r.h <= 0) return;
    ctx.fillStyle = color(i);
    ctx.fillRect(r.x, r.y, r.w, r.h);
  });
}

const hue = (i: number, count: number): string =>
  `hsl(${HUE_LOW + ((HUE_HIGH - HUE_LOW) * i) / Math.max(count - 1, 1)} 85% 60%)`;

/** Draws the whole HUD into `ctx` (in CSS pixels; the caller scales for the device). */
export function drawHud(ctx: PlotContext, view: HudView): void {
  const layout = hudLayout(view.lines.length);
  ctx.clearRect(0, 0, layout.width, layout.height);

  ctx.font = TEXT_FONT;
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillStyle = TEXT_COLOR;
  view.lines.forEach((line, i) => ctx.fillText(line, layout.meter.x, layout.lineY[i] ?? 0));

  // Level meter: rms fill with a peak marker; empty when silent.
  const { meter } = layout;
  ctx.fillStyle = TRACK_COLOR;
  ctx.fillRect(meter.x, meter.y, meter.w, meter.h);
  const frame = view.frame;
  if (frame !== null && !frame.level.silent) {
    ctx.fillStyle = METER_COLOR;
    ctx.fillRect(meter.x, meter.y, meter.w * meterFraction(frame.level.rms), meter.h);
    const peakX = meter.x + meter.w * meterFraction(frame.level.peak);
    ctx.fillStyle = PEAK_COLOR;
    ctx.fillRect(peakX - PEAK_MARKER_WIDTH / 2, meter.y, PEAK_MARKER_WIDTH, meter.h);
  } else {
    ctx.font = LABEL_FONT;
    ctx.textAlign = "right";
    ctx.fillStyle = SILENT_COLOR;
    ctx.fillText(
      frame === null ? "NO FRAME" : "SILENT",
      meter.x + meter.w - 4,
      meter.y + meter.h / 2,
    );
  }

  // Track behind the bars, so empty bars still show where they would be.
  for (const area of [layout.bands, layout.spectrum]) {
    ctx.fillStyle = TRACK_COLOR;
    ctx.fillRect(area.x, area.y + area.h - 1, area.w, 1);
  }
  if (frame !== null) {
    const bands = barRects(frame.bands, layout.bands, BAND_GAP);
    fillRects(ctx, bands, (i) => hue(i, bands.length));
    const bins = barRects(frame.spectrum, layout.spectrum, SPECTRUM_GAP);
    fillRects(ctx, bins, (i) => hue(i, bins.length));
  }

  ctx.font = LABEL_FONT;
  ctx.textAlign = "center";
  ctx.fillStyle = LABEL_COLOR;
  const slot = layout.bands.w / BAND_LABELS.length;
  BAND_LABELS.forEach((label, i) =>
    ctx.fillText(label, layout.bands.x + (i + 0.5) * slot, layout.labelsY),
  );
  ctx.fillText("spectrum", layout.spectrum.x + layout.spectrum.w / 2, layout.labelsY);
}

export interface Hud {
  /** The HUD's own canvas, for snapshots. */
  readonly canvas: HTMLCanvasElement;
  setVisible(visible: boolean): void;
  isVisible(): boolean;
  /** Redraws the HUD. Does nothing while it is hidden, so a hidden HUD costs no time. */
  draw(view: HudView): void;
}

/** The debug HUD (§11.3): a panel in the top-left corner, legible over any desktop. It ignores
 * the mouse and never takes focus. */
export function createHud(parent: HTMLElement, visible = true): Hud {
  const canvas = document.createElement("canvas");
  canvas.id = "hud";
  canvas.hidden = !visible;
  parent.append(canvas);
  const ctx = canvas.getContext("2d");

  return {
    canvas,
    setVisible(next) {
      canvas.hidden = !next;
    },
    isVisible: () => !canvas.hidden,
    draw(view) {
      if (canvas.hidden || ctx === null) return;
      const layout = hudLayout(view.lines.length);
      const dpr = window.devicePixelRatio;
      const width = Math.round(layout.width * dpr);
      const height = Math.round(layout.height * dpr);
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
        canvas.style.width = `${layout.width}px`;
        canvas.style.height = `${layout.height}px`;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      drawHud(ctx, view);
    },
  };
}
