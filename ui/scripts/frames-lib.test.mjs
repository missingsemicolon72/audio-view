import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULTS,
  FRAME_FILE_PATTERN,
  UsageError,
  decodePngDataUrl,
  frameFileName,
  parseArgs,
  selectFrames,
  summaryLines,
} from "./frames-lib.mjs";

test("parseArgs needs --features and fills in the defaults", () => {
  assert.throws(() => parseArgs([]), UsageError);
  const a = parseArgs(["--features", "out/features.json"]);
  assert.deepEqual(a, {
    help: false,
    features: "out/features.json",
    out: DEFAULTS.out,
    every: 30,
    from: null,
    to: null,
    max: 60,
    width: 960,
    height: 540,
    hud: "on",
    timeoutS: 180,
    edgePath: null,
  });
  assert.deepEqual(parseArgs(["--help"]), { help: true });
});

test("parseArgs reads every option", () => {
  const a = parseArgs([
    "--features=f.json",
    "--out",
    "o",
    "--every",
    "2",
    "--from",
    "4.5",
    "--to",
    "6",
    "--max",
    "10",
    "--size",
    "1280x720",
    "--hud",
    "off",
    "--timeout-seconds",
    "30",
    "--edge-path",
    "C:/edge.exe",
  ]);
  assert.equal(a.help, false);
  assert.deepEqual(
    [a.every, a.from, a.to, a.max, a.width, a.height, a.hud, a.timeoutS, a.edgePath],
    [2, 4.5, 6, 10, 1280, 720, "off", 30, "C:/edge.exe"],
  );
});

test("parseArgs rejects what makes no sense, saying which option", () => {
  const bad = (args, text) =>
    assert.throws(
      () => parseArgs(["--features", "f", ...args]),
      (e) => e instanceof UsageError && e.message.includes(text),
    );
  bad(["--every", "0"], "--every");
  bad(["--every", "1.5"], "--every");
  bad(["--every", "x"], "--every");
  bad(["--from", "-1"], "--from");
  bad(["--from", "5", "--to", "4"], "--to");
  bad(["--max", "1000"], "--max");
  bad(["--size", "big"], "--size");
  bad(["--size", "10x10"], "--size");
  bad(["--hud", "maybe"], "--hud");
  bad(["--timeout-seconds", "1"], "--timeout-seconds");
  bad(["--nonsense"], "nonsense");
  assert.throws(() => parseArgs(["--features", "f", "stray"]), UsageError);
});

const times = Array.from({ length: 600 }, (_, i) => 0.04 + i / 60);

test("selectFrames takes every n-th frame of the range", () => {
  const picks = selectFrames(times, { from: null, to: null, every: 30, max: 60 });
  assert.equal(picks.length, 20);
  assert.deepEqual(picks.slice(0, 3), [0, 30, 60]);
  const inRange = selectFrames(times, { from: 2, to: 3, every: 6, max: 60 });
  assert.ok(inRange.every((i) => times[i] >= 2 && times[i] <= 3));
  // The first picture is the first frame in range, then every 6th after it.
  assert.equal(times[inRange[0] - 1] < 2, true);
  assert.deepEqual(
    inRange.slice(1).map((i, k) => i - inRange[k]),
    new Array(inRange.length - 1).fill(6),
  );
});

test("selectFrames refuses too many pictures and empty ranges, with advice", () => {
  assert.throws(
    () => selectFrames(times, { from: null, to: null, every: 1, max: 60 }),
    (e) =>
      e instanceof UsageError && e.message.includes("--max 60") && e.message.includes("--every"),
  );
  assert.throws(
    () => selectFrames(times, { from: 100, to: null, every: 1, max: 60 }),
    (e) => e instanceof UsageError && e.message.includes("no frame"),
  );
  assert.throws(() => selectFrames([], { from: null, to: null, every: 1, max: 60 }), UsageError);
});

test("frame file names sort by index and are matched by the clean-up pattern", () => {
  const name = frameFileName(250, 4.2095);
  assert.equal(name, "frame-00250-t4.210.png");
  assert.ok(FRAME_FILE_PATTERN.test(name));
  assert.ok(!FRAME_FILE_PATTERN.test("sheet.png"));
  assert.ok(!FRAME_FILE_PATTERN.test("frame-1.png.bak"));
  assert.ok(frameFileName(9, 0.1) < frameFileName(10, 0.2));
});

test("decodePngDataUrl returns the bytes of a PNG and refuses anything else", () => {
  const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 1, 2, 3]);
  const url = `data:image/png;base64,${png.toString("base64")}`;
  assert.deepEqual(decodePngDataUrl(url), png);
  assert.throws(() => decodePngDataUrl("data:image/jpeg;base64,AAAA"), /PNG data URL/);
  assert.throws(() => decodePngDataUrl(undefined), /PNG data URL/);
  assert.throws(() => decodePngDataUrl("data:image/png;base64,AAAA"), /not a PNG/);
});

const summary = {
  frames: 718,
  seconds: 11.98,
  silentFrames: 234,
  events: { kick: 24, hit: 24, snare: 0, hat: 0 },
  hitGlow: { count: 24, min: 0.96, median: 1, max: 1 },
  hitsNotShown: 0,
  valleyGlow: { count: 23, min: 0.03, median: 0.03, max: 0.04 },
  glow: { mean: 0.47, max: 1, fractionAbove90: 0.09 },
  settledSilentFrames: 100,
  settledSilentMaxAlpha: 0,
  idleMaxAlpha: 0,
  glowToAlpha: 0.99,
  limiter: { heldFrames: 0, mostFlashes: 2 },
};

test("summaryLines reports a good run with OK on every check", () => {
  const text = summaryLines(summary).join("\n");
  assert.match(text, /718 frames over 12\.0 s, 234 of them silent/);
  assert.match(text, /OK\s+low-end pulses that lit the glow \(at least 0\.6\): 24 of 24/);
  assert.match(text, /OK\s+drawn alpha after 2 s of silence: max 0\.0000/);
  assert.match(text, /OK\s+the picture follows the glow: correlation 0\.990/);
  assert.doesNotMatch(text, /CHECK/);
});

test("summaryLines flags what needs a look", () => {
  const worse = {
    ...summary,
    hitsNotShown: 3,
    settledSilentMaxAlpha: 0.02,
    idleMaxAlpha: 0.01,
    glowToAlpha: 0.2,
  };
  const lines = summaryLines(worse);
  assert.equal(lines.filter((l) => l.startsWith("CHECK")).length, 4);
  assert.match(lines.join("\n"), /21 of 24/);
  // Unseen pulses are explained when the safety limiter was holding the glow back.
  assert.doesNotMatch(lines.join("\n"), /safety limiter held back/);
  const limited = summaryLines({
    ...worse,
    limiter: { heldFrames: 251, mostFlashes: 3 },
  }).join("\n");
  assert.match(limited, /safety limiter held back 251 frames, which keeps pulses from showing/);
  const noSilence = summaryLines({ ...summary, settledSilentFrames: 0 }).join("\n");
  assert.match(noSilence, /darkness was not checked/);
});
