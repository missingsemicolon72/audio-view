// Frame harness runner (CLAUDE.md §11.4): npm --prefix ui run frames -- --features <file> ...
//
// Starts the Vite dev server on 127.0.0.1 (loopback only), opens the renderer page in
// Microsoft Edge (headless; the installed browser, nothing is downloaded) with ?harness, feeds
// it the frames of a 'viz-cli analyze' file and steps it frame by frame with explicit times
// (harness.ts). Writes pictures of the page and numbers about the run. Dev tool only: it
// pictures the page, never the desktop, and it touches no audio.

import { mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { createServer } from "vite";
import {
  FRAME_FILE_PATTERN,
  OUTPUT_NAMES,
  USAGE,
  UsageError,
  decodePngDataUrl,
  frameFileName,
  parseArgs,
  selectFrames,
  summaryLines,
} from "./frames-lib.mjs";

const UI_DIR = resolve(fileURLToPath(new URL("..", import.meta.url)));
/** Frames handed to the page per call, so one message stays a reasonable size. */
const CHUNK = 400;
/** First port tried for the dev server; Vite takes the next free one if it is busy. 1420 is
 * left alone, because `cargo tauri dev` uses it. */
const FIRST_PORT = 5273;
const PAGE_READY_MS = 30000;

/** Where relative paths start: where npm was run, not the ui folder it changes into. */
const baseDir = process.env.INIT_CWD ?? process.cwd();

async function readFeatures(path) {
  let text;
  try {
    text = await readFile(path, "utf8");
  } catch (error) {
    throw new UsageError(`could not read ${path}: ${error.message}`);
  }
  let json;
  try {
    json = JSON.parse(text);
  } catch (error) {
    throw new UsageError(`${path} is not JSON: ${error.message}`);
  }
  if (json === null || typeof json !== "object" || !Array.isArray(json.frames)) {
    throw new UsageError(`${path} has no "frames" list: was it made by 'viz-cli analyze'?`);
  }
  if (json.frames.length === 0) throw new UsageError(`${path} has no frames`);
  return json;
}

/** Removes the pictures and files of an earlier run from the folder (only ours, by name). */
async function clearPreviousOutput(dir) {
  let names;
  try {
    names = await readdir(dir);
  } catch {
    return;
  }
  const ours = new Set(Object.values(OUTPUT_NAMES));
  for (const name of names) {
    if (ours.has(name) || FRAME_FILE_PATTERN.test(name)) await rm(join(dir, name));
  }
}

async function launchEdge(edgePath) {
  try {
    return await chromium.launch(
      edgePath === null
        ? { channel: "msedge", headless: true }
        : { executablePath: edgePath, headless: true },
    );
  } catch (error) {
    throw new Error(
      `could not start Microsoft Edge: ${error.message.split("\n")[0]}\n` +
        "Edge must be installed; if it is somewhere unusual, pass --edge-path <msedge.exe>.",
      { cause: error },
    );
  }
}

async function run(options, closers) {
  const featuresPath = resolve(baseDir, options.features);
  const outDir = resolve(baseDir, options.out);
  const file = await readFeatures(featuresPath);
  const frames = file.frames;
  const picks = selectFrames(
    frames.map((f) => f.t),
    options,
  );
  const picked = new Set(picks);

  const server = await createServer({
    root: UI_DIR,
    configFile: join(UI_DIR, "vite.config.ts"),
    logLevel: "warn",
    clearScreen: false,
    server: {
      host: "127.0.0.1",
      port: FIRST_PORT,
      strictPort: false,
      open: false,
      hmr: false,
      watch: null,
    },
  });
  closers.push(() => server.close());
  await server.listen();
  const url = server.resolvedUrls?.local[0];
  if (url === undefined) throw new Error("the dev server did not report its address");

  const browser = await launchEdge(options.edgePath);
  closers.push(() => browser.close());
  const page = await browser.newPage({
    viewport: { width: options.width, height: options.height },
    deviceScaleFactor: 1,
  });
  const problems = [];
  page.on("pageerror", (error) => problems.push(`page error: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() !== "error") return;
    // "Failed to load resource" does not say which; the message's location does. The browser
    // itself asks for /favicon.ico, which the dev server does not have: not a problem.
    if (message.text().startsWith("Failed to load resource")) {
      const url = message.location().url;
      if (!url.endsWith("/favicon.ico")) problems.push(`failed to load ${url}`);
      return;
    }
    problems.push(`console error: ${message.text()}`);
  });

  await page.goto(`${url}?harness&hud=${options.hud}`);
  await page.waitForFunction(
    () => window.__audioviewHarness !== undefined || window.__audioviewHarnessError !== undefined,
    null,
    { timeout: PAGE_READY_MS },
  );
  const startupError = await page.evaluate(() => window.__audioviewHarnessError ?? null);
  if (startupError !== null) {
    throw new Error(`the page could not start its renderer: ${startupError}`);
  }

  for (let i = 0; i < frames.length; i += CHUNK) {
    const error = await page.evaluate(
      (chunk) => window.__audioviewHarness.add(chunk),
      frames.slice(i, i + CHUNK),
    );
    if (error !== null) throw new Error(`${basename(featuresPath)}: ${error}`);
  }
  await page.evaluate(
    (label) => window.__audioviewHarness.start(label),
    `features: ${basename(featuresPath)}`,
  );

  await mkdir(outDir, { recursive: true });
  await clearPreviousOutput(outDir);
  const written = [];
  for (let i = 0; i < frames.length; i++) {
    const shot = picked.has(i);
    await page.evaluate(
      ([index, thumbnail]) => window.__audioviewHarness.step(index, thumbnail),
      [i, shot],
    );
    if (shot) {
      const name = frameFileName(i, frames[i].t);
      await page.screenshot({ path: join(outDir, name), type: "png" });
      written.push(name);
    }
  }

  // The trace picture shows the same span as the frame pictures (--from, --to).
  const result = await page.evaluate((range) => window.__audioviewHarness.finish(range), {
    fromS: options.from,
    toS: options.to,
  });
  await writeFile(join(outDir, OUTPUT_NAMES.trace), decodePngDataUrl(result.tracePng));
  written.push(OUTPUT_NAMES.trace);
  if (result.sheetPng !== null) {
    await writeFile(join(outDir, OUTPUT_NAMES.sheet), decodePngDataUrl(result.sheetPng));
    written.push(OUTPUT_NAMES.sheet);
  }
  await writeFile(join(outDir, OUTPUT_NAMES.rows), JSON.stringify(result.rows));
  await writeFile(join(outDir, OUTPUT_NAMES.summary), JSON.stringify(result.summary, null, 2));
  written.push(OUTPUT_NAMES.rows, OUTPUT_NAMES.summary);

  console.log(`${basename(featuresPath)}: ${frames.length} frames stepped in Edge`);
  for (const line of summaryLines(result.summary)) console.log(line);
  console.log(
    `wrote ${picks.length} frame pictures and ${written.length - picks.length} other files to ${outDir}`,
  );
  if (problems.length > 0) {
    console.log("the page reported problems:");
    for (const problem of problems) console.log(`  ${problem}`);
    process.exitCode = 1;
  }
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  if (options.help) {
    console.log(USAGE);
    return;
  }
  const closers = [];
  let timer;
  const closeAll = async () => {
    for (const close of closers.splice(0).reverse()) await close().catch(() => undefined);
  };
  const timedOut = new Promise((_, reject) => {
    timer = setTimeout(
      () => reject(new Error(`gave up after ${options.timeoutS} s (--timeout-seconds)`)),
      options.timeoutS * 1000,
    );
  });
  process.once("SIGINT", () => {
    closeAll().finally(() => process.exit(130));
  });
  try {
    await Promise.race([run(options, closers), timedOut]);
  } finally {
    clearTimeout(timer);
    await closeAll();
  }
}

main().catch((error) => {
  if (error instanceof UsageError) {
    console.error(`error: ${error.message}\n\n${USAGE}`);
  } else {
    console.error(`error: ${error instanceof Error ? error.message : String(error)}`);
  }
  process.exit(1);
});
