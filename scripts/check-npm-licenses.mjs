// @ts-check
/**
 * npm licence check (CLAUDE.md section 9): fails when a package in the lockfile has a licence
 * that is not on the allowlist in `npm-license-policy.mjs`. Reads the lockfile only, so it needs
 * no node_modules and works the same locally and in CI.
 *
 * Like check-tracked-files.mjs this has no "am I the entry point" detection on purpose: a guard
 * must fail closed, so running it always runs the check.
 *
 * Usage: node scripts/check-npm-licenses.mjs [--lockfile <path>]   (default: ui/package-lock.json)
 * Exit codes: 0 = ok, 1 = licence violation, 2 = lockfile missing or unreadable.
 */
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { findLicenseViolations } from "./npm-license-policy.mjs";

/** @returns {string} */
function lockfilePath() {
  const flag = process.argv.indexOf("--lockfile");
  const given = flag === -1 ? undefined : process.argv[flag + 1];
  if (given !== undefined) {
    return resolve(given);
  }
  return join(dirname(fileURLToPath(import.meta.url)), "..", "ui", "package-lock.json");
}

/** @returns {number} the process exit code */
function main() {
  const path = lockfilePath();
  /** @type {Record<string, import("./npm-license-policy.mjs").LockPackage>} */
  let packages;
  try {
    const lock = /** @type {{ packages?: unknown }} */ (JSON.parse(readFileSync(path, "utf8")));
    if (typeof lock.packages !== "object" || lock.packages === null) {
      throw new Error("no `packages` object (needs lockfileVersion 2 or 3)");
    }
    packages = /** @type {Record<string, import("./npm-license-policy.mjs").LockPackage>} */ (
      lock.packages
    );
  } catch (error) {
    const why = error instanceof Error ? error.message : String(error);
    console.error(`npm licence check: cannot read ${path}: ${why}`);
    return 2;
  }

  const checked = Object.keys(packages).filter((key) => key !== "").length;
  const violations = findLicenseViolations(packages);
  if (violations.length === 0) {
    console.log(`npm licence check passed: ${checked} packages checked.`);
    return 0;
  }
  console.error(
    `npm licence check FAILED: ${violations.length} of ${checked} packages are off the allowlist.`,
  );
  for (const v of violations) {
    console.error(
      `  ${v.name}@${v.version}  ${v.license}  (${v.reason})${v.dev ? "  [dev only]" : ""}`,
    );
  }
  return 1;
}

process.exitCode = main();
