// @ts-check
/**
 * G6 guard (CLAUDE.md section 2.2): fails when git tracks, or would track, a file that breaks
 * the audio-hygiene policy in `g6-policy.mjs`.
 *
 * "Would track" means untracked files that .gitignore does not hide, so this one command
 * covers both the "git status shows no stray audio" check and the CI check.
 *
 * This file has no "am I the entry point" detection on purpose: a guard must fail closed, so
 * running it always runs the check.
 *
 * Usage: node scripts/check-tracked-files.mjs   (run from anywhere inside the repo)
 * Exit codes: 0 = ok, 1 = policy violation, 2 = not a git repository or git failed.
 */
import { execFileSync } from "node:child_process";
import { statSync } from "node:fs";
import { join } from "node:path";
import { findViolations } from "./g6-policy.mjs";

/** Largest `git ls-files` output we will read, in bytes. */
const MAX_GIT_OUTPUT_BYTES = 64 * 1024 * 1024;

/** @returns {number} the process exit code */
function main() {
  /** @type {string} */
  let root;
  /** @type {string[]} */
  let files;
  try {
    root = execFileSync("git", ["rev-parse", "--show-toplevel"], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
    const listing = execFileSync(
      "git",
      ["ls-files", "-z", "--cached", "--others", "--exclude-standard"],
      { cwd: root, encoding: "utf8", maxBuffer: MAX_GIT_OUTPUT_BYTES },
    );
    files = [...new Set(listing.split("\0").filter(Boolean))];
  } catch {
    console.error("G6 check: not inside a git repository, or git failed.");
    return 2;
  }

  /** @param {string} path */
  const sizeOf = (path) => {
    try {
      return statSync(join(root, path)).size;
    } catch {
      return null;
    }
  };

  const violations = findViolations(files, sizeOf);
  if (violations.length === 0) {
    console.log(`G6 check passed: ${files.length} files checked.`);
    return 0;
  }
  console.error(`G6 check FAILED: ${violations.length} file(s) break the audio policy.`);
  for (const { path, reason } of violations) {
    console.error(`  ${path}: ${reason}`);
  }
  return 1;
}

process.exitCode = main();
