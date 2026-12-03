/**
 * Reads back what the overlay itself drew (never the desktop), so a run can show numerically
 * that silence renders dark and that the bass drives brightness (`--pixel-probe`, a dev check).
 */

export interface ProbeSample {
  timeS: number;
  /** The visual's input (bass drive) and the glow it drew with, 0-1. */
  drive: number;
  glow: number;
  /** Alpha of the canvas's middle column, 0-1. Premultiplied, so alpha 0 means nothing drawn. */
  meanAlpha: number;
  maxAlpha: number;
}

export interface ProbeSummary {
  samples: number;
  /** Samples where the visual had nothing to show (drive and glow both 0). */
  idle: { samples: number; maxAlpha: number };
  /** Samples with some glow. */
  active: { samples: number; meanAlpha: number; maxAlpha: number };
  /** Pearson correlation of drive with mean alpha (input to picture) and of glow with mean alpha. */
  correlation: { driveToAlpha: number; glowToAlpha: number };
}

/** Pearson correlation; 0 when either list does not vary. */
export function correlation(xs: readonly number[], ys: readonly number[]): number {
  const n = Math.min(xs.length, ys.length);
  if (n < 2) return 0;
  let mx = 0;
  let my = 0;
  for (let i = 0; i < n; i++) {
    mx += xs[i] ?? 0;
    my += ys[i] ?? 0;
  }
  mx /= n;
  my /= n;
  let sxy = 0;
  let sxx = 0;
  let syy = 0;
  for (let i = 0; i < n; i++) {
    const dx = (xs[i] ?? 0) - mx;
    const dy = (ys[i] ?? 0) - my;
    sxy += dx * dy;
    sxx += dx * dx;
    syy += dy * dy;
  }
  return sxx > 0 && syy > 0 ? sxy / Math.sqrt(sxx * syy) : 0;
}

export function summarizeProbe(samples: readonly ProbeSample[]): ProbeSummary {
  const idle = samples.filter((s) => s.drive === 0 && s.glow === 0);
  const active = samples.filter((s) => s.glow > 0);
  const max = (list: readonly ProbeSample[]): number =>
    list.reduce((m, s) => Math.max(m, s.maxAlpha), 0);
  return {
    samples: samples.length,
    idle: { samples: idle.length, maxAlpha: max(idle) },
    active: {
      samples: active.length,
      meanAlpha:
        active.length === 0 ? 0 : active.reduce((t, s) => t + s.meanAlpha, 0) / active.length,
      maxAlpha: max(active),
    },
    correlation: {
      driveToAlpha: correlation(
        samples.map((s) => s.drive),
        samples.map((s) => s.meanAlpha),
      ),
      glowToAlpha: correlation(
        samples.map((s) => s.glow),
        samples.map((s) => s.meanAlpha),
      ),
    },
  };
}

/** Takes one sample every `intervalMs`, up to `capacity` samples. */
export class PixelProbe {
  readonly samples: ProbeSample[] = [];
  private column = new Uint8Array(0);
  private lastMs = Number.NEGATIVE_INFINITY;

  constructor(
    private readonly intervalMs = 100,
    private readonly capacity = 600,
  ) {}

  /** Call right after drawing, in the same animation frame. */
  sample(
    gl: WebGL2RenderingContext,
    nowMs: number,
    status: Readonly<Record<string, number>>,
  ): void {
    if (nowMs - this.lastMs < this.intervalMs || this.samples.length >= this.capacity) return;
    this.lastMs = nowMs;
    const width = gl.drawingBufferWidth;
    const height = gl.drawingBufferHeight;
    if (this.column.length !== height * 4) this.column = new Uint8Array(height * 4);
    gl.readPixels(Math.floor(width / 2), 0, 1, height, gl.RGBA, gl.UNSIGNED_BYTE, this.column);
    let sum = 0;
    let max = 0;
    for (let i = 3; i < this.column.length; i += 4) {
      const a = (this.column[i] ?? 0) / 255;
      sum += a;
      max = Math.max(max, a);
    }
    this.samples.push({
      timeS: nowMs / 1000,
      drive: status.drive ?? 0,
      glow: status.glow ?? 0,
      meanAlpha: height > 0 ? sum / height : 0,
      maxAlpha: max,
    });
  }
}
