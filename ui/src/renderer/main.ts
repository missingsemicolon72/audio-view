import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { APP_NAME } from "./app-info";
import { startFeatureStream, type FeatureStream } from "./feature-stream";
import { FrameStats } from "./frame-stats";
import { createOverlayRenderer, DEFAULT_RENDER_OPTIONS, type RenderOptions } from "./gl";
import { createHud } from "./hud";
import type { IpcSummary } from "./ipc-stats";
import { startIpcTest, type IpcTestRun } from "./ipc-test";
import {
  OVERLAY_STATE_EVENT,
  type IpcTestConfig,
  type OverlayStartState,
  type OverlayState,
} from "./overlay-state";
import "./style.css";

/** How often the frame-timing summary is sent to the shell, in milliseconds. */
const REPORT_INTERVAL_MS = 5000;
/** How often the on-screen text is refreshed, in milliseconds. */
const HUD_INTERVAL_MS = 250;
const HOTKEY_HELP = "Ctrl+Alt+Shift+O click-through | Ctrl+Alt+Shift+Q quit";

document.title = APP_NAME;

/** False when the page runs in a plain browser (npm run dev) instead of the Tauri shell. */
const inTauri = "__TAURI_INTERNALS__" in window;
const TITLE = `${APP_NAME} overlay (M1 dev)`;

/** One HUD line about the live FeatureFrame stream. */
function streamLine(stream: FeatureStream): string {
  const s = stream.summary();
  const rate = s.arrivalIntervalMs.mean > 0 ? 1000 / s.arrivalIntervalMs.mean : 0;
  const frame = stream.latest();
  const level =
    frame === null
      ? "no frames yet"
      : frame.level.silent
        ? "silent"
        : `rms ${(20 * Math.log10(Math.max(frame.level.rms, Number.MIN_VALUE))).toFixed(1)} dBFS`;
  const bad = stream.badMessages() > 0 ? ` | bad ${stream.badMessages()}` : "";
  return `audio: ${rate.toFixed(1)} frames/s | lost ${s.lost} | jitter p95 ${s.jitterMs.p95.toFixed(1)} ms | ${level}${bad}`;
}

async function start(): Promise<void> {
  const app = document.getElementById("app");
  if (app === null) throw new Error("#app is missing from index.html");
  const hud = createHud(app);
  const canvas = document.createElement("canvas");
  canvas.id = "overlay-canvas";
  app.prepend(canvas);

  let clickThrough: boolean | null = null;
  let exitAtMs: number | null = null;
  let options: RenderOptions = DEFAULT_RENDER_OPTIONS;
  let ipcConfig: IpcTestConfig | null = null;
  if (inTauri) {
    const initial = await invoke<OverlayStartState>("get_overlay_state");
    clickThrough = initial.clickThrough;
    exitAtMs = performance.now() + initial.remainingMs;
    options = { blank: initial.render === "blank", scale: initial.renderScale };
    ipcConfig = initial.ipcTest;
    await listen<OverlayState>(OVERLAY_STATE_EVENT, (event) => {
      clickThrough = event.payload.clickThrough;
    });
  }
  const renderLabel = `${options.blank ? "blank" : "pattern"} @ ${Math.round(options.scale * 100)}%`;

  let renderer;
  try {
    renderer = createOverlayRenderer(canvas, options);
  } catch (error) {
    hud.setLines([TITLE, `FAILED: ${String(error)}`]);
    return;
  }

  const stats = new FrameStats();
  let previousFrameMs: number | null = null;
  let lastReportMs = 0;
  let lastHudMs = 0;
  let ipcRun: IpcTestRun | null = null;
  let ipcSummary: IpcSummary | null = null;
  let stream: FeatureStream | null = null;
  let streamError: string | null = null;

  const ipcReport = (): object | null =>
    ipcRun === null
      ? null
      : {
          config: ipcRun.config,
          received: ipcRun.received(),
          badMessages: ipcRun.badMessages(),
          rawBytesPerFrame: ipcRun.rawBytesPerFrame(),
          summary: ipcSummary,
        };

  const report = (nowMs: number): void => {
    if (!inTauri) return;
    const summary = {
      ...stats.summary(),
      uptimeMs: Math.round(nowMs),
      devicePixelRatio: window.devicePixelRatio,
      canvas: { width: canvas.width, height: canvas.height },
      inner: { width: window.innerWidth, height: window.innerHeight },
      screen: { width: window.screen.width, height: window.screen.height },
      gl: renderer.info,
      render: options,
      ipc: ipcReport(),
      featureStream:
        stream === null
          ? { error: streamError }
          : {
              received: stream.received(),
              badMessages: stream.badMessages(),
              lastTenSeconds: stream.summary(),
            },
    };
    invoke("report_stats", { stats: summary }).catch(() => undefined);
  };

  const frame = (nowMs: number): void => {
    const workStart = performance.now();
    renderer.resize();
    renderer.render(nowMs / 1000);
    const jsMs = performance.now() - workStart;

    if (previousFrameMs !== null) stats.record(nowMs - previousFrameMs, jsMs);
    previousFrameMs = nowMs;
    if (ipcRun !== null && ipcSummary === null && ipcRun.finished(nowMs)) {
      ipcSummary = ipcRun.summary();
    }

    if (nowMs - lastHudMs >= HUD_INTERVAL_MS) {
      lastHudMs = nowMs;
      const s = stats.summary();
      const state = clickThrough === null ? "n/a (browser)" : clickThrough ? "ON" : "OFF";
      const remaining =
        exitAtMs === null ? "n/a" : `${Math.max(0, Math.ceil((exitAtMs - nowMs) / 1000))} s`;
      hud.setLines([
        TITLE,
        `click-through: ${state}   exits in: ${remaining}`,
        HOTKEY_HELP,
        `${s.fps.toFixed(1)} fps | interval p95 ${s.intervalMs.p95.toFixed(1)} ms | js ${s.jsMs.mean.toFixed(2)} ms`,
        `canvas ${canvas.width}x${canvas.height} @ dpr ${window.devicePixelRatio.toFixed(2)} | ${renderLabel} | alpha ${renderer.info.premultipliedAlpha ? "premultiplied" : "NOT premultiplied"}`,
        renderer.info.renderer,
        ...(stream !== null
          ? [streamLine(stream)]
          : streamError !== null
            ? [`audio: FAILED: ${streamError}`]
            : []),
        ...(ipcRun === null
          ? []
          : [
              `IPC ${ipcRun.config.mode}: ${ipcRun.received()}/${ipcRun.expected} frames${ipcSummary === null ? "" : ` | done, jitter p95 ${ipcSummary.jitterMs.p95.toFixed(2)} ms`}`,
            ]),
      ]);
    }
    if (nowMs - lastReportMs >= REPORT_INTERVAL_MS) {
      lastReportMs = nowMs;
      report(nowMs);
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);

  // Started after the render loop, so they run under the normal rendering load. The S3 test
  // runs alone, so audio frames do not skew its timing.
  if (ipcConfig !== null) {
    ipcRun = await startIpcTest(ipcConfig);
  } else if (inTauri) {
    try {
      stream = await startFeatureStream();
    } catch (error) {
      streamError = String(error);
    }
  }
}

start().catch((error: unknown) => {
  document.title = `${APP_NAME}: ${String(error)}`;
});
