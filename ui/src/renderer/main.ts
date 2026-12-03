import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { APP_NAME } from "./app-info";
import { JitterBuffer, TimelineSource, type FeatureSource } from "./feature-source";
import { startFeatureStream, type FeatureStream } from "./feature-stream";
import { FrameStats } from "./frame-stats";
import { createGlContext, fitCanvas } from "./gl";
import { createHud } from "./hud";
import type { IpcSummary } from "./ipc-stats";
import { startIpcTest, type IpcTestRun } from "./ipc-test";
import {
  OVERLAY_STATE_EVENT,
  type IpcTestConfig,
  type OverlayStartState,
  type OverlayState,
  type RenderMode,
  type SourceKind,
} from "./overlay-state";
import { PixelProbe, summarizeProbe } from "./pixel-probe";
import { kickTimeline, kickTimelineDuration } from "./timeline";
import type { Visual } from "./visual";
import { createBassGlow } from "./visuals/bass-glow";
import { createBlank, createTestPattern } from "./visuals/test-pattern";
import "./style.css";

/** How often the frame-timing summary is sent to the shell, in milliseconds. */
const REPORT_INTERVAL_MS = 5000;
/** How often the on-screen text is refreshed, in milliseconds. */
const HUD_INTERVAL_MS = 250;
/** Longest step passed to a visual, seconds; a longer pause (hidden window) counts as this. */
const MAX_DT_S = 0.1;
const HOTKEY_HELP = "Ctrl+Alt+Shift+O click-through | Ctrl+Alt+Shift+Q quit";

document.title = APP_NAME;

/** False when the page runs in a plain browser (npm run dev) instead of the Tauri shell. */
const inTauri = "__TAURI_INTERNALS__" in window;
const TITLE = `${APP_NAME} overlay (M1 dev)`;

function createVisual(mode: RenderMode): Visual {
  switch (mode) {
    case "bass":
      return createBassGlow();
    case "pattern":
      return createTestPattern();
    case "blank":
      return createBlank();
  }
}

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

function statusLine(visual: Visual): string {
  const parts = Object.entries(visual.status()).map(
    ([key, value]) => `${key} ${Number.isInteger(value) ? value : value.toFixed(2)}`,
  );
  return `${visual.name}: ${parts.length === 0 ? "-" : parts.join(" | ")}`;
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
  let mode: RenderMode = "bass";
  let scale = 1;
  // A plain browser has no audio engine, so it always plays the synthetic timeline.
  let sourceKind: SourceKind = "timeline";
  let probe: PixelProbe | null = null;
  let ipcConfig: IpcTestConfig | null = null;
  if (inTauri) {
    const initial = await invoke<OverlayStartState>("get_overlay_state");
    clickThrough = initial.clickThrough;
    exitAtMs = performance.now() + initial.remainingMs;
    mode = initial.render;
    scale = initial.renderScale;
    sourceKind = initial.source;
    probe = initial.pixelProbe ? new PixelProbe() : null;
    ipcConfig = initial.ipcTest;
    await listen<OverlayState>(OVERLAY_STATE_EVENT, (event) => {
      clickThrough = event.payload.clickThrough;
    });
  }

  const visual = createVisual(mode);
  let context: ReturnType<typeof createGlContext>;
  try {
    context = createGlContext(canvas);
    visual.init(context.gl);
  } catch (error) {
    hud.setLines([TITLE, `FAILED: ${String(error)}`]);
    return;
  }
  const { gl, info: glInfo } = context;
  const renderLabel = `${visual.name} @ ${Math.round(scale * 100)}%`;

  const stats = new FrameStats();
  let previousFrameMs: number | null = null;
  let lastReportMs = 0;
  let lastHudMs = 0;
  let ipcRun: IpcTestRun | null = null;
  let ipcSummary: IpcSummary | null = null;
  let stream: FeatureStream | null = null;
  let streamError: string | null = null;
  let source: FeatureSource | null = null;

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
      gl: glInfo,
      render: { mode, scale },
      source: sourceKind,
      visual: { name: visual.name, status: visual.status() },
      probe: probe === null ? null : summarizeProbe(probe.samples),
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
    if (fitCanvas(gl, canvas, scale)) {
      visual.resize(canvas.width, canvas.height, window.devicePixelRatio * scale);
    }
    const dt = previousFrameMs === null ? 0 : Math.min(MAX_DT_S, (nowMs - previousFrameMs) / 1000);
    visual.update(dt, nowMs / 1000, source?.frameAt(nowMs) ?? null);
    visual.render(gl);
    probe?.sample(gl, nowMs, visual.status());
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
        `canvas ${canvas.width}x${canvas.height} @ dpr ${window.devicePixelRatio.toFixed(2)} | ${renderLabel} | alpha ${glInfo.premultipliedAlpha ? "premultiplied" : "NOT premultiplied"}`,
        glInfo.renderer,
        ...(stream !== null
          ? [streamLine(stream)]
          : streamError !== null
            ? [`audio: FAILED: ${streamError}`]
            : sourceKind === "timeline" && ipcConfig === null
              ? ["source: synthetic kick timeline (no audio)"]
              : []),
        statusLine(visual),
        ...(probe === null ? [] : [`pixel probe: ${probe.samples.length} samples`]),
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
  } else if (sourceKind === "timeline") {
    source = new TimelineSource(kickTimeline(), kickTimelineDuration());
  } else {
    const buffer = new JitterBuffer();
    try {
      stream = await startFeatureStream((f, arrivalMs) => buffer.push(f, arrivalMs));
      source = buffer;
    } catch (error) {
      streamError = String(error);
    }
  }
}

start().catch((error: unknown) => {
  document.title = `${APP_NAME}: ${String(error)}`;
});
