// @ts-check
/**
 * The G6 audio-hygiene policy (CLAUDE.md section 2.2) as pure functions, so it can be tested
 * without git. `check-tracked-files.mjs` applies it to the files git tracks or would track.
 *
 * A file is rejected when it is:
 *   - anything under `local-corpus/` or `out/` at the repo root (the owner's real tracks and
 *     analysis dumps),
 *   - a video file or a raw PCM/dump file, anywhere,
 *   - audio in any format other than `.wav`, or a `.wav` outside a `tests/fixtures/` directory,
 *   - a fixture larger than MAX_FIXTURE_BYTES.
 */
import { posix } from "node:path";

/** Directories at the repo root whose contents must never be committed. */
export const FORBIDDEN_ROOT_DIRS = ["local-corpus", "out"];

/** The only audio format a small synthetic fixture may use. */
export const FIXTURE_AUDIO_EXTENSIONS = new Set([".wav"]);

/** Audio formats that are never allowed (real music usually arrives in these). */
export const OTHER_AUDIO_EXTENSIONS = new Set([
  ".mp3",
  ".flac",
  ".ogg",
  ".oga",
  ".opus",
  ".m4a",
  ".aac",
  ".wma",
  ".aif",
  ".aiff",
]);

/** Video formats that are never allowed. */
export const VIDEO_EXTENSIONS = new Set([
  ".mp4",
  ".m4v",
  ".mkv",
  ".mov",
  ".avi",
  ".webm",
  ".wmv",
  ".flv",
]);

/** Raw sample or dump files. `viz-cli --dump-pcm` writes to `out/`, never to a tracked path. */
export const DUMP_EXTENSIONS = new Set([".pcm", ".raw", ".dump"]);

/** Largest allowed fixture in bytes. G6 says "under about 1 MB"; this is 1 MiB. */
export const MAX_FIXTURE_BYTES = 1024 * 1024;

/**
 * @typedef {{ path: string, reason: string }} Violation
 */

/**
 * @param {string} path repo-relative path with forward slashes
 * @returns {boolean} true when the file sits in a `tests/fixtures/` directory at any depth
 */
function isInFixtureDir(path) {
  const dirs = path.split("/").slice(0, -1);
  return dirs.some((dir, i) => dir === "tests" && dirs[i + 1] === "fixtures");
}

/**
 * @param {string} path repo-relative path with forward slashes
 * @param {(path: string) => number | null} sizeOf size in bytes, or null if the file is gone
 * @returns {string | null} why the file breaks G6, or null if it is fine
 */
function checkFile(path, sizeOf) {
  const segments = path.split("/");
  if (segments.length > 1 && FORBIDDEN_ROOT_DIRS.includes(segments[0] ?? "")) {
    return `under ${segments[0]}/, which is never committed`;
  }

  const ext = posix.extname(path).toLowerCase();
  if (VIDEO_EXTENSIONS.has(ext)) {
    return `video file (${ext}); videos are never committed`;
  }
  if (DUMP_EXTENSIONS.has(ext)) {
    return `raw sample/dump file (${ext}); dumps belong in out/ and are never committed`;
  }
  if (OTHER_AUDIO_EXTENSIONS.has(ext)) {
    return `audio format ${ext} is not allowed; only small synthetic .wav fixtures under tests/fixtures/`;
  }
  if (FIXTURE_AUDIO_EXTENSIONS.has(ext)) {
    if (!isInFixtureDir(path)) {
      return "audio outside a tests/fixtures/ directory";
    }
    const size = sizeOf(path);
    if (size !== null && size > MAX_FIXTURE_BYTES) {
      return `fixture is ${size} bytes, over the ${MAX_FIXTURE_BYTES} byte limit`;
    }
  }
  return null;
}

/**
 * @param {string[]} files repo-relative paths with forward slashes
 * @param {(path: string) => number | null} sizeOf size in bytes, or null if the file is gone
 * @returns {Violation[]}
 */
export function findViolations(files, sizeOf) {
  /** @type {Violation[]} */
  const violations = [];
  for (const path of files) {
    const reason = checkFile(path, sizeOf);
    if (reason !== null) {
      violations.push({ path, reason });
    }
  }
  return violations;
}
