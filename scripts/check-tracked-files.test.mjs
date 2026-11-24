// @ts-check
// Run with: node --test "scripts/**/*.test.mjs"
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, describe, test } from "node:test";
import { fileURLToPath } from "node:url";
import { findViolations, MAX_FIXTURE_BYTES } from "./g6-policy.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const script = join(here, "check-tracked-files.mjs");
const realGitignore = join(here, "..", ".gitignore");

describe("findViolations", () => {
  /** @param {Record<string, number>} sizes */
  const sizeOf = (sizes) => (/** @type {string} */ path) => sizes[path] ?? null;

  /** @param {string[]} files @param {Record<string, number>} [sizes] */
  const reasons = (files, sizes = {}) => findViolations(files, sizeOf(sizes)).map((v) => v.path);

  test("accepts ordinary files", () => {
    assert.deepEqual(reasons(["README.md", "crates/viz-dsp/src/lib.rs", "docs/ideas.md"]), []);
  });

  test("rejects anything under local-corpus/ or out/ at the repo root", () => {
    assert.deepEqual(reasons(["local-corpus/notes.txt", "out/features.json"]), [
      "local-corpus/notes.txt",
      "out/features.json",
    ]);
  });

  test("allows a nested folder that merely contains the name out", () => {
    assert.deepEqual(reasons(["ui/out/readme.md", "docs/local-corpus/x.md"]), []);
  });

  test("rejects video and raw dump files everywhere, even in fixtures", () => {
    assert.deepEqual(
      reasons(["clip.mp4", "tests/fixtures/clip.webm", "dump.pcm", "tests/fixtures/x.raw"]),
      ["clip.mp4", "tests/fixtures/clip.webm", "dump.pcm", "tests/fixtures/x.raw"],
    );
  });

  test("rejects non-wav audio even inside tests/fixtures/", () => {
    assert.deepEqual(reasons(["tests/fixtures/song.mp3", "a/tests/fixtures/b.flac"]), [
      "tests/fixtures/song.mp3",
      "a/tests/fixtures/b.flac",
    ]);
  });

  test("rejects wav outside tests/fixtures/", () => {
    assert.deepEqual(
      reasons(["kick.wav", "docs/kick.wav", "fixtures/kick.wav", "tests/kick.wav"]),
      ["kick.wav", "docs/kick.wav", "fixtures/kick.wav", "tests/kick.wav"],
    );
  });

  test("accepts a small wav fixture at any depth", () => {
    const files = ["tests/fixtures/kick.wav", "crates/viz-dsp/tests/fixtures/sub/click.wav"];
    assert.deepEqual(reasons(files, Object.fromEntries(files.map((f) => [f, 500_000]))), []);
  });

  test("enforces the size limit exactly", () => {
    const ok = "tests/fixtures/ok.wav";
    const big = "tests/fixtures/big.wav";
    assert.deepEqual(
      reasons([ok, big], {
        [ok]: MAX_FIXTURE_BYTES,
        [big]: MAX_FIXTURE_BYTES + 1,
      }),
      [big],
    );
  });

  test("matches extensions case-insensitively", () => {
    assert.deepEqual(reasons(["Track.MP3", "KICK.WAV", "movie.MP4"]), [
      "Track.MP3",
      "KICK.WAV",
      "movie.MP4",
    ]);
  });

  test("does not confuse a longer name with an audio extension", () => {
    assert.deepEqual(reasons(["docs/wav-notes.md", "kick.wav.txt", "mp3"]), []);
  });

  test("reports one reason per file", () => {
    const [v] = findViolations(["local-corpus/song.mp3"], () => null);
    assert.match(v?.reason ?? "", /local-corpus/);
  });
});

describe("check-tracked-files.mjs in a real git repo", () => {
  /** @type {string[]} */
  const dirs = [];
  after(() => {
    for (const dir of dirs) rmSync(dir, { recursive: true, force: true });
  });

  /** A scratch repo that uses the project's real .gitignore. */
  function makeRepo() {
    const dir = mkdtempSync(join(tmpdir(), "audioview-g6-"));
    dirs.push(dir);
    execFileSync("git", ["init", "-q"], { cwd: dir });
    copyFileSync(realGitignore, join(dir, ".gitignore"));
    return dir;
  }

  /** @param {string} dir @param {string} rel @param {number | string} [content] */
  function put(dir, rel, content = "x") {
    const full = join(dir, rel);
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, typeof content === "number" ? Buffer.alloc(content) : content);
  }

  /** @param {string} cwd */
  function run(cwd) {
    const r = spawnSync(process.execPath, [script], { cwd, encoding: "utf8" });
    return { code: r.status, text: `${r.stdout}${r.stderr}` };
  }

  test("passes when audio only exists in ignored folders", () => {
    const dir = makeRepo();
    put(dir, "docs/notes.md");
    put(dir, "local-corpus/track.mp3");
    put(dir, "out/dump.pcm");
    const r = run(dir);
    assert.equal(r.code, 0, r.text);
  });

  test("fails when an ignored corpus file is force-added", () => {
    const dir = makeRepo();
    put(dir, "local-corpus/track.mp3");
    execFileSync("git", ["add", "-f", "local-corpus/track.mp3"], { cwd: dir });
    const r = run(dir);
    assert.equal(r.code, 1, r.text);
    assert.match(r.text, /local-corpus\/track\.mp3/);
  });

  test("fails on a stray untracked audio file that .gitignore does not hide", () => {
    const dir = makeRepo();
    put(dir, "song.mp3");
    const r = run(dir);
    assert.equal(r.code, 1, r.text);
    assert.match(r.text, /song\.mp3/);
  });

  test("passes a small wav fixture and fails one over the limit", () => {
    const dir = makeRepo();
    put(dir, "tests/fixtures/kick.wav", 1000);
    assert.equal(run(dir).code, 0);
    put(dir, "tests/fixtures/huge.wav", MAX_FIXTURE_BYTES + 1);
    const r = run(dir);
    assert.equal(r.code, 1, r.text);
    assert.match(r.text, /huge\.wav/);
    assert.doesNotMatch(r.text, /kick\.wav/);
  });

  test("works when started from a subdirectory", () => {
    const dir = makeRepo();
    put(dir, "docs/notes.md");
    put(dir, "song.mp3");
    const r = run(join(dir, "docs"));
    assert.equal(r.code, 1, r.text);
    assert.match(r.text, /song\.mp3/);
  });

  test("exits 2 outside a git repository", () => {
    const dir = mkdtempSync(join(tmpdir(), "audioview-g6-nogit-"));
    dirs.push(dir);
    const r = run(dir);
    assert.equal(r.code, 2, r.text);
  });
});
