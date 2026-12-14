// Pure helpers of the frame harness runner (frames.mjs): command line, which frames to
// capture, decoding the pictures, and the text summary. No browser and no files here, so they
// can be tested on their own (frames-lib.test.mjs).

import { parseArgs as parseNodeArgs } from "node:util";

export const USAGE = `Usage: npm --prefix ui run frames -- --features <file.json> [options]

Steps the real renderer page through the frames of a 'viz-cli analyze' file in Microsoft Edge
(headless, no download) and writes pictures and numbers about how the glow responded.

  --features <file>        features JSON from 'viz-cli analyze' (required)
  --out <dir>              output folder (default out/frames)
  --every <n>              take a picture of every n-th frame (default 30, about 2 a second)
  --from <seconds>         first picture at or after this time (default: the start); also
                           where trace.png starts
  --to <seconds>           last picture at or before this time (default: the end); also where
                           trace.png ends (the summary always covers the whole file)
  --max <n>                most pictures allowed (default 60)
  --size <width>x<height>  page size in pixels (default 960x540)
  --hud on|off             show the debug HUD in the full-size pictures (default on)
  --timeout-seconds <n>    give up after this long (default 180)
  --edge-path <file>       msedge.exe to use, if Edge is not in its usual place
  --help                   show this text

Writes to the output folder: frame-<index>-t<seconds>.png (the page), sheet.png (all pictures
on one sheet), trace.png (spectrogram, band levels, bass, punch and glow, drum events marked,
over the chosen span), trace.json (one row per
frame) and summary.json. Relative paths are relative to where you ran npm.`;

export const DEFAULTS = {
  out: "out/frames",
  every: 30,
  max: 60,
  width: 960,
  height: 540,
  hud: "on",
  timeoutS: 180,
};

/** Names of the files written next to the frame pictures. */
export const OUTPUT_NAMES = {
  sheet: "sheet.png",
  trace: "trace.png",
  rows: "trace.json",
  summary: "summary.json",
};

/** Matches the names of the frame pictures, so a new run can clear the old ones. */
export const FRAME_FILE_PATTERN = /^frame-\d+-t[\d.]+\.png$/;

export class UsageError extends Error {
  constructor(message) {
    super(message);
    this.name = "UsageError";
  }
}

function number(name, text, { min, max, integer }) {
  const value = Number(text);
  if (text === "" || !Number.isFinite(value) || (integer && !Number.isInteger(value))) {
    throw new UsageError(`--${name} must be ${integer ? "a whole " : "a "}number, got "${text}"`);
  }
  if (value < min || value > max) {
    throw new UsageError(`--${name} must be between ${min} and ${max}, got ${value}`);
  }
  return value;
}

/**
 * Reads the command line (without node and the script name).
 * @returns {{help: true} | {help: false, features: string, out: string, every: number,
 *   from: number | null, to: number | null, max: number, width: number, height: number,
 *   hud: "on" | "off", timeoutS: number, edgePath: string | null}}
 */
export function parseArgs(argv) {
  let values;
  try {
    ({ values } = parseNodeArgs({
      args: argv,
      allowPositionals: false,
      strict: true,
      options: {
        features: { type: "string" },
        out: { type: "string" },
        every: { type: "string" },
        from: { type: "string" },
        to: { type: "string" },
        max: { type: "string" },
        size: { type: "string" },
        hud: { type: "string" },
        "timeout-seconds": { type: "string" },
        "edge-path": { type: "string" },
        help: { type: "boolean" },
      },
    }));
  } catch (error) {
    throw new UsageError(error instanceof Error ? error.message : String(error));
  }
  if (values.help === true) return { help: true };
  if (values.features === undefined || values.features === "") {
    throw new UsageError("--features <file> is required");
  }

  let width = DEFAULTS.width;
  let height = DEFAULTS.height;
  if (values.size !== undefined) {
    const match = /^(\d+)x(\d+)$/.exec(values.size);
    if (match === null) throw new UsageError(`--size must look like 960x540, got "${values.size}"`);
    width = number("size width", match[1], { min: 320, max: 3840, integer: true });
    height = number("size height", match[2], { min: 180, max: 2160, integer: true });
  }
  const hud = values.hud ?? DEFAULTS.hud;
  if (hud !== "on" && hud !== "off") throw new UsageError(`--hud must be on or off, got "${hud}"`);

  const from = values.from === undefined ? null : number("from", values.from, { min: 0, max: 1e6 });
  const to = values.to === undefined ? null : number("to", values.to, { min: 0, max: 1e6 });
  if (from !== null && to !== null && to < from) {
    throw new UsageError(`--to (${to}) is before --from (${from})`);
  }
  return {
    help: false,
    features: values.features,
    out: values.out ?? DEFAULTS.out,
    every:
      values.every === undefined
        ? DEFAULTS.every
        : number("every", values.every, { min: 1, max: 100000, integer: true }),
    from,
    to,
    max:
      values.max === undefined
        ? DEFAULTS.max
        : number("max", values.max, { min: 1, max: 500, integer: true }),
    width,
    height,
    hud,
    timeoutS:
      values["timeout-seconds"] === undefined
        ? DEFAULTS.timeoutS
        : number("timeout-seconds", values["timeout-seconds"], { min: 5, max: 3600 }),
    edgePath: values["edge-path"] ?? null,
  };
}

/**
 * Which frames get a picture: from the first frame at or after `from`, every `every`-th one,
 * up to `to`. The page steps every frame regardless; this only picks the ones that are shot.
 * @param {number[]} times capture time of each frame, seconds, in order
 * @returns {number[]} indexes into `times`
 */
export function selectFrames(times, { from, to, every, max }) {
  const inRange = [];
  for (let i = 0; i < times.length; i++) {
    const t = times[i];
    if ((from === null || t >= from) && (to === null || t <= to)) inRange.push(i);
  }
  if (inRange.length === 0) {
    const last = times.length === 0 ? 0 : times[times.length - 1];
    throw new UsageError(`no frame lies in the chosen range; the file covers up to ${last} s`);
  }
  const chosen = inRange.filter((_, k) => k % every === 0);
  if (chosen.length > max) {
    throw new UsageError(
      `${chosen.length} pictures were asked for, more than --max ${max}; raise --every or narrow --from/--to`,
    );
  }
  return chosen;
}

/** File name of the picture of frame `index`, captured at `t` seconds. */
export function frameFileName(index, t) {
  return `frame-${String(index).padStart(5, "0")}-t${t.toFixed(3)}.png`;
}

const PNG_PREFIX = "data:image/png;base64,";
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47];

/** The bytes of a PNG given as a data URL, checked to be a PNG. */
export function decodePngDataUrl(url) {
  if (typeof url !== "string" || !url.startsWith(PNG_PREFIX)) {
    throw new Error("the page did not return a PNG data URL");
  }
  const bytes = Buffer.from(url.slice(PNG_PREFIX.length), "base64");
  if (!PNG_SIGNATURE.every((b, i) => bytes[i] === b)) throw new Error("the data is not a PNG");
  return bytes;
}

const fixed = (value, places = 2) => value.toFixed(places);

/**
 * The summary of a run as text lines. Each check says OK or CHECK; CHECK means look at it, not
 * necessarily that something is broken (a track can legitimately hit the flash limiter).
 * @param {import("../src/renderer/harness-model").TraceSummary} s
 */
export function summaryLines(s, { shownGlow = 0.6 } = {}) {
  const verdict = (ok) => (ok ? "OK   " : "CHECK");
  const lines = [
    `${s.frames} frames over ${fixed(s.seconds, 1)} s, ${s.silentFrames} of them silent`,
    `events on the frames: ${s.events.kick} kicks, ${s.events.snare} snares, ${s.events.hat} hats; ${s.events.hit} low-end pulses started (kicks and other bass hits)`,
  ];
  if (s.hitGlow.count > 0) {
    lines.push(
      `${verdict(s.hitsNotShown === 0)} low-end pulses that lit the glow (at least ${shownGlow}): ` +
        `${s.hitGlow.count - s.hitsNotShown} of ${s.hitGlow.count}; ` +
        `peak glow min ${fixed(s.hitGlow.min)}, median ${fixed(s.hitGlow.median)}, max ${fixed(s.hitGlow.max)}`,
    );
  }
  if (s.hitsNotShown > 0 && s.limiter.heldFrames > 0) {
    lines.push(
      `      the safety limiter held back ${s.limiter.heldFrames} frames, which keeps pulses from showing when they come faster than 3 flashes a second`,
    );
  }
  if (s.valleyGlow.count > 0) {
    lines.push(
      `      glow just before the next pulse: median ${fixed(s.valleyGlow.median)}, highest ${fixed(s.valleyGlow.max)}`,
    );
  }
  lines.push(
    `      glow overall: mean ${fixed(s.glow.mean)}, max ${fixed(s.glow.max)}, ` +
      `${fixed(s.glow.fractionAbove90 * 100, 0)}% of frames above 0.9`,
  );
  lines.push(
    s.settledSilentFrames === 0
      ? "      silence: no stretch of 2 s of silence in this file, so darkness was not checked"
      : `${verdict(s.settledSilentMaxAlpha === 0)} drawn alpha after 2 s of silence: max ${fixed(s.settledSilentMaxAlpha, 4)} over ${s.settledSilentFrames} frames`,
  );
  lines.push(
    `${verdict(s.idleMaxAlpha === 0)} drawn alpha while the glow is 0: max ${fixed(s.idleMaxAlpha, 4)}`,
  );
  lines.push(
    `${verdict(s.glowToAlpha > 0.95 || s.glow.max === 0)} the picture follows the glow: correlation ${fixed(s.glowToAlpha, 3)}`,
  );
  lines.push(
    `      safety limiter: held back ${s.limiter.heldFrames} frames, at most ${fixed(s.limiter.mostFlashes, 1)} flashes in a second`,
  );
  return lines;
}
