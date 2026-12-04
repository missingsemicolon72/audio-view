import { invoke } from "@tauri-apps/api/core";
import type { Hud } from "./hud";

/**
 * Dev check (`--snapshot-dir`): pictures of the overlay's own canvases, so a run can be looked
 * at afterwards. The glow canvas is transparent, so it is drawn over a dark stand-in for the
 * desktop; the desktop itself is never captured.
 */

/** Stand-in desktop colour behind the glow. */
const BACKGROUND = "#1b1b1f";
/** The HUD's CSS background (style.css), drawn behind its canvas. */
const HUD_BACKGROUND = "rgba(0, 0, 0, 0.65)";
/** Header that carries the picture name; must match src-tauri/src/overlay.rs. */
const NAME_HEADER = "x-snapshot-name";

/** Glow level that counts as the peak of a kick, 0-1. */
const PEAK_AT = 0.8;
/** Glow range that counts as "mid-fade" after a peak, 0-1. */
const MID_FROM = 0.3;
const MID_TO = 0.5;

/**
 * Decides when to take the three pictures: at the first kick peak, at the first mid-fade after
 * it, and at the first fully dark moment after it. Each is taken once.
 */
export class SnapshotPlan {
  private readonly taken = new Set<string>();

  /** Returns the name of the picture to take now, if any. */
  observe(glow: number): string | null {
    if (!this.taken.has("peak")) return glow >= PEAK_AT ? this.take("peak") : null;
    if (!this.taken.has("mid") && glow >= MID_FROM && glow <= MID_TO) return this.take("mid");
    if (!this.taken.has("dark") && glow === 0) return this.take("dark");
    return null;
  }

  private take(name: string): string {
    this.taken.add(name);
    return name;
  }
}

/**
 * Draws the glow canvas (as just rendered) and the HUD onto a dark background. Call right
 * after rendering, in the same animation frame, because the glow canvas is cleared after that.
 */
export function composeSnapshot(glowCanvas: HTMLCanvasElement, hud: Hud): HTMLCanvasElement {
  const out = document.createElement("canvas");
  out.width = glowCanvas.width;
  out.height = glowCanvas.height;
  const ctx = out.getContext("2d");
  if (ctx === null) throw new Error("no 2D context for the snapshot");
  ctx.fillStyle = BACKGROUND;
  ctx.fillRect(0, 0, out.width, out.height);
  ctx.drawImage(glowCanvas, 0, 0);
  if (hud.isVisible()) {
    const pixelsPerCss = glowCanvas.width / Math.max(glowCanvas.clientWidth, 1);
    const box = hud.canvas.getBoundingClientRect();
    const [x, y, w, h] = [box.left, box.top, box.width, box.height].map((v) => v * pixelsPerCss);
    ctx.fillStyle = HUD_BACKGROUND;
    ctx.fillRect(x ?? 0, y ?? 0, w ?? 0, h ?? 0);
    ctx.drawImage(hud.canvas, x ?? 0, y ?? 0, w ?? 0, h ?? 0);
  }
  return out;
}

/** Encodes a composed snapshot as PNG and hands it to the shell to save under `name`. */
export async function saveSnapshot(name: string, picture: HTMLCanvasElement): Promise<void> {
  const blob = await new Promise<Blob | null>((resolve) => picture.toBlob(resolve, "image/png"));
  if (blob === null) throw new Error("could not encode the snapshot");
  const bytes = new Uint8Array(await blob.arrayBuffer());
  await invoke("save_snapshot", bytes, { headers: { [NAME_HEADER]: name } });
}
