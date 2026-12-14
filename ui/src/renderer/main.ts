import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { FeatureFrame } from "../shared/FeatureFrame";
import { APP_NAME } from "./app-info";
import { JitterBuffer, TimelineSource, type FeatureSource } from "./feature-source";
import { startFeatureStream, type FeatureStream } from "./feature-stream";
import { FrameStats } from "./frame-stats";
import { createGlContext, fitCanvas } from "./gl";
import { createHud } from "./hud";
import {
  calibrationLine,
  delayLine,
  eventsLine,
  levelLine,
  semanticsLine,
  truncate,
} from "./hud-model";
import type { IpcSummary } from "./ipc-stats";
import { startIpcTest, type IpcTestRun } from "./ipc-test";
import {
  DELAY_STATE_EVENT,
  HUD_STATE_EVENT,
  OVERLAY_STATE_EVENT,
  type CalibrationInfo,
  type DelayState,
  type HudState,
  type IpcTestConfig,
  type OverlayStartState,
  type OverlayState,
  type RenderMode,
  type SourceKind,
} from "./overlay-state";
import { PixelProbe, summarizeProbe } from "./pixel-probe";
import { Semantics } from "./semantics";
import { composeSnapshot, saveSnapshot, SnapshotPlan } from "./snapshot";
import { kickTimeline, kickTimelineDuration } from "./timeline";
import type { Visual } from "./visual";
import { createBassGlow } from "./visuals/bass-glow";
import { createBlank, createTestPattern } from "./visuals/test-pattern";
import "./style.css";

/** How often the frame-timing summary is sent to the shell, in milliseconds. */
const REPORT_INTERVAL_MS = 5000;
/** How often the HUD's statistics lines are rebuilt, in milliseconds. Everything else on the
 * HUD, text and plots, is redrawn every frame. */
const HUD_SLOW_INTERVAL_MS = 250;
/** Longest step passed to a visual, seconds; a longer pause (hidden window) counts as this. */
const MAX_DT_S = 0.1;
const HOTKEY_HELP = "Ctrl+Alt+Shift: O click-through | H HUD | Q quit";
/** Key that shows or hides the HUD in a plain browser, where there is no global hotkey. */
const BROWSER_HUD_KEY = "h";

document.title = APP_NAME;

/** False when the page runs in a plain browser (npm run dev) instead of the Tauri shell. */
const inTauri = "__TAURI_INTERNALS__" in window;
const pageParams = new URLSearchParams(window.location.search);
/** `?harness` in a plain browser: the frame harness (`npm run frames`, harness.ts) steps the
 * render loop by hand with frames of its own, instead of the animation loop. `&hud=off` hides
 * the HUD. */
const harnessMode = !inTauri && pageParams.has("harness");
const TITLE = `${APP_NAME} overlay (M2 dev)`;
/** First HUD line while the dev test `--flash-limiter off` is running (CLAUDE.md §8.3: never
 * silent). Without the limiter the glow can flash more than 3 times a second; `held` below then
 * counts the frames the limiter would have held back. */
const FLASH_LIMITER_OFF_LINE = "FLASH LIMITER OFF (dev test): held = would have held";

function createVisual(mode: RenderMode, enforceFlashLimit: boolean): Visual {
  switch (mode) {
    case "bass":
      return createBassGlow(enforceFlashLimit);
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
  const bad = stream.badMessages() > 0 ? ` | bad ${stream.badMessages()}` : "";
  return `audio: ${rate.toFixed(1)} frames/s | lost ${s.lost} | jitter p95 ${s.jitterMs.p95.toFixed(1)} ms${bad}`;
}

function statusLine(visual: Visual): string {
  const parts = Object.entries(visual.status()).map(
    ([key, value]) => `${key} ${Number.isInteger(value) ? value : value.toFixed(2)}`,
  );
  return `${visual.name}: ${parts.length === 0 ? "-" : parts.join(" | ")}`;
}

interface SnapshotResult {
  name: string;
  ok: boolean;
  error?: string;
}

async function start(): Promise<void> {
  const app = document.getElementById("app");
  if (app === null) throw new Error("#app is missing from index.html");
  const hud = createHud(app);
  const canvas = document.createElement("canvas");
  canvas.id = "overlay-canvas";
  app.prepend(canvas);
  if (harnessMode) document.documentElement.dataset.harness = "";

  let hudChanges = 0;
  const setHud = (visible: boolean): void => {
    hud.setVisible(visible);
    hudChanges += 1;
  };

  // The visual delay (§4.4) is set from the control window through the shell. The jitter
  // buffer only exists once the stream has started, so the value is kept here and applied
  // whenever either side changes.
  let visualDelayMs = 0;
  let buffer: JitterBuffer | null = null;
  const setVisualDelay = (ms: number): void => {
    visualDelayMs = ms;
    if (buffer !== null) buffer.delayMs = ms;
  };

  let clickThrough: boolean | null = null;
  let exitAtMs: number | null = null;
  let mode: RenderMode = "bass";
  let scale = 1;
  // A plain browser has no audio engine, so it always plays the synthetic timeline.
  let sourceKind: SourceKind = "timeline";
  let probe: PixelProbe | null = null;
  let snapshotPlan: SnapshotPlan | null = null;
  let ipcConfig: IpcTestConfig | null = null;
  let calibration: CalibrationInfo | null = null;
  // G15: the flash limiter is on unless the dev test `--flash-limiter off` was given.
  let flashLimiter = true;
  if (inTauri) {
    const initial = await invoke<OverlayStartState>("get_overlay_state");
    clickThrough = initial.clickThrough;
    exitAtMs = performance.now() + initial.remainingMs;
    mode = initial.render;
    scale = initial.renderScale;
    sourceKind = initial.source;
    probe = initial.pixelProbe ? new PixelProbe() : null;
    snapshotPlan = initial.snapshots ? new SnapshotPlan() : null;
    ipcConfig = initial.ipcTest;
    calibration = initial.calibration;
    hud.setVisible(initial.hud);
    flashLimiter = initial.flashLimiter !== false;
    setVisualDelay(initial.visualDelayMs);
    await listen<OverlayState>(OVERLAY_STATE_EVENT, (event) => {
      clickThrough = event.payload.clickThrough;
    });
    await listen<HudState>(HUD_STATE_EVENT, (event) => setHud(event.payload.visible));
    await listen<DelayState>(DELAY_STATE_EVENT, (event) =>
      setVisualDelay(event.payload.visualDelayMs),
    );
  } else {
    window.addEventListener("keydown", (event) => {
      if (event.key.toLowerCase() === BROWSER_HUD_KEY) setHud(!hud.isVisible());
    });
    if (harnessMode && pageParams.get("hud") === "off") hud.setVisible(false);
  }

  const visual = createVisual(mode, flashLimiter);
  let context: ReturnType<typeof createGlContext>;
  try {
    context = createGlContext(canvas);
    visual.init(context.gl);
  } catch (error) {
    hud.draw({ lines: [TITLE, `FAILED: ${String(error)}`], frame: null });
    if (harnessMode) Reflect.set(window, "__audioviewHarnessError", String(error));
    return;
  }
  const { gl, info: glInfo } = context;
  const renderLabel = `${visual.name} @ ${Math.round(scale * 100)}%`;

  const stats = new FrameStats();
  const semantics = new Semantics();
  let previousFrameMs: number | null = null;
  let lastReportMs = 0;
  let lastSlowLinesMs = Number.NEGATIVE_INFINITY;
  let ipcRun: IpcTestRun | null = null;
  let ipcSummary: IpcSummary | null = null;
  let stream: FeatureStream | null = null;
  let streamError: string | null = null;
  let source: FeatureSource | null = null;
  /** The frame the last picture showed, and what the harness says its frames are. */
  let lastShown: FeatureFrame | null = null;
  let harnessLabel: string | null = null;
  const snapshotResults: SnapshotResult[] = [];
  /** Sum and count of the shown frames' ages, per visual delay setting: shows the slider
   * really moves the picture (the mean age grows by the delay). */
  const ageByDelay = new Map<number, { sum: number; samples: number }>();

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
    const box = hud.canvas.getBoundingClientRect();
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
      flashLimiter,
      visual: { name: visual.name, status: visual.status() },
      hud: {
        visible: hud.isVisible(),
        changes: hudChanges,
        box: hud.isVisible() ? { x: box.x, y: box.y, width: box.width, height: box.height } : null,
      },
      snapshots: snapshotResults,
      visualDelayMs,
      frameAgeByDelay: Object.fromEntries(
        [...ageByDelay].map(([delay, a]) => [
          String(delay),
          { samples: a.samples, meanAgeMs: a.sum / a.samples },
        ]),
      ),
      probe: probe === null ? null : summarizeProbe(probe.samples),
      ipc: ipcReport(),
      featureStream:
        stream === null
          ? { error: streamError }
          : {
              received: stream.received(),
              badMessages: stream.badMessages(),
              onsets: stream.onsetCounts(),
              lastTenSeconds: stream.summary(),
            },
    };
    invoke("report_stats", { stats: summary }).catch(() => undefined);
  };

  /** HUD lines that need sorted histories, so they are only rebuilt a few times a second. */
  let slowLines = { stats: "", source: null as string | null };
  const refreshSlowLines = (): void => {
    const s = stats.summary();
    slowLines = {
      // The harness shows its own fixed text here: timings would make its pictures differ
      // from run to run.
      stats:
        harnessLabel ??
        `${s.fps.toFixed(1)} fps | frame p95 ${s.intervalMs.p95.toFixed(1)} ms | js ${s.jsMs.mean.toFixed(2)} ms`,
      source: harnessMode
        ? null
        : stream !== null
          ? streamLine(stream)
          : streamError !== null
            ? `audio: FAILED: ${streamError}`
            : sourceKind === "timeline" && ipcConfig === null
              ? "source: synthetic kick timeline (no audio)"
              : null,
    };
  };

  /** The HUD's text lines. Level, delay and bass state are rebuilt every frame, so the text
   * always agrees with the plots; the rest comes from `slowLines`. */
  const buildHudLines = (nowMs: number, shown: FeatureFrame | null): string[] => {
    const state = clickThrough === null ? "n/a" : clickThrough ? "ON" : "OFF";
    const remaining =
      exitAtMs === null ? "n/a" : `${Math.max(0, Math.ceil((exitAtMs - nowMs) / 1000))} s`;
    const delay =
      buffer === null
        ? { visualMs: null, holdMs: null, ageMs: null }
        : {
            visualMs: buffer.delayMs,
            holdMs: buffer.options.holdMs,
            ageMs: shown === null ? null : buffer.ageMs(shown, nowMs),
          };
    const lines = [
      TITLE,
      ...(flashLimiter ? [] : [FLASH_LIMITER_OFF_LINE]),
      `click-through ${state} | exits in ${remaining}`,
      HOTKEY_HELP,
      slowLines.stats,
      `canvas ${canvas.width}x${canvas.height} @ dpr ${window.devicePixelRatio.toFixed(2)} | ${renderLabel}${glInfo.premultipliedAlpha ? "" : " | NOT premultiplied"}`,
      glInfo.renderer,
      ...(slowLines.source === null ? [] : [slowLines.source]),
      ...(stream === null ? [] : [eventsLine(stream.onsetCounts())]),
      levelLine(shown),
      semanticsLine(semantics.values()),
      delayLine(delay),
      ...(calibration === null ? [] : [calibrationLine(calibration)]),
      statusLine(visual),
      ...(probe === null ? [] : [`pixel probe: ${probe.samples.length} samples`]),
      ...(ipcRun === null
        ? []
        : [
            `IPC ${ipcRun.config.mode}: ${ipcRun.received()}/${ipcRun.expected} frames${ipcSummary === null ? "" : ` | done, jitter p95 ${ipcSummary.jitterMs.p95.toFixed(2)} ms`}`,
          ]),
    ];
    return lines.map((line) => truncate(line));
  };

  const frame = (nowMs: number): void => {
    const workStart = performance.now();
    if (fitCanvas(gl, canvas, scale)) {
      visual.resize(canvas.width, canvas.height, window.devicePixelRatio * scale);
    }
    const dt = previousFrameMs === null ? 0 : Math.min(MAX_DT_S, (nowMs - previousFrameMs) / 1000);
    const shown = source?.frameAt(nowMs) ?? null;
    lastShown = shown;
    visual.update(dt, nowMs / 1000, semantics.update(dt, shown), shown);
    visual.render(gl);
    if (buffer !== null && shown !== null) {
      const age = buffer.ageMs(shown, nowMs);
      if (age !== null) {
        const entry = ageByDelay.get(visualDelayMs) ?? { sum: 0, samples: 0 };
        ageByDelay.set(visualDelayMs, { sum: entry.sum + age, samples: entry.samples + 1 });
      }
    }
    probe?.sample(gl, nowMs, visual.status());

    // A hidden HUD costs nothing: no text, no plots.
    if (hud.isVisible()) {
      if (nowMs - lastSlowLinesMs >= HUD_SLOW_INTERVAL_MS) {
        lastSlowLinesMs = nowMs;
        refreshSlowLines();
      }
      hud.draw({ lines: buildHudLines(nowMs, shown), frame: shown });
    }

    const picture = snapshotPlan?.observe(visual.status().glow ?? 0);
    if (picture !== undefined && picture !== null) {
      saveSnapshot(picture, composeSnapshot(canvas, hud))
        .then(() => snapshotResults.push({ name: picture, ok: true }))
        .catch((error: unknown) =>
          snapshotResults.push({ name: picture, ok: false, error: String(error) }),
        );
    }
    const jsMs = performance.now() - workStart;

    if (previousFrameMs !== null) stats.record(nowMs - previousFrameMs, jsMs);
    previousFrameMs = nowMs;
    if (ipcRun !== null && ipcSummary === null && ipcRun.finished(nowMs)) {
      ipcSummary = ipcRun.summary();
    }
    if (nowMs - lastReportMs >= REPORT_INTERVAL_MS) {
      lastReportMs = nowMs;
      report(nowMs);
    }
    if (!harnessMode) requestAnimationFrame(frame);
  };

  if (harnessMode) {
    // Frames of the harness's own, stepped by hand: no animation loop, no timeline, no stream.
    const { installHarness } = await import("./harness");
    installHarness({
      canvas,
      gl,
      draw: frame,
      shown: () => lastShown,
      semantics: () => semantics.values(),
      punchStarted: () => semantics.punchStarted(),
      visualStatus: () => visual.status(),
      setSource: (newSource, label) => {
        source = newSource;
        harnessLabel = label;
      },
    });
    return;
  }
  requestAnimationFrame(frame);

  // Started after the render loop, so they run under the normal rendering load. The S3 test
  // runs alone, so audio frames do not skew its timing.
  if (ipcConfig !== null) {
    ipcRun = await startIpcTest(ipcConfig);
  } else if (sourceKind === "timeline") {
    source = new TimelineSource(kickTimeline(), kickTimelineDuration());
  } else {
    const live = new JitterBuffer();
    live.delayMs = visualDelayMs;
    try {
      stream = await startFeatureStream((f, arrivalMs) => live.push(f, arrivalMs));
      buffer = live;
      source = live;
    } catch (error) {
      streamError = String(error);
    }
  }
}

start().catch((error: unknown) => {
  document.title = `${APP_NAME}: ${String(error)}`;
});
