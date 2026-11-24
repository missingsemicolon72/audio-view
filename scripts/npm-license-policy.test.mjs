// @ts-check
// Run with: node --test "scripts/**/*.test.mjs"
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, describe, test } from "node:test";
import { fileURLToPath } from "node:url";
import { evaluateLicense, findLicenseViolations } from "./npm-license-policy.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "check-npm-licenses.mjs");

describe("evaluateLicense", () => {
  /** @param {string} expression */
  const allowed = (expression) => evaluateLicense(expression).allowed;

  test("accepts plain allowed identifiers, case-insensitively", () => {
    assert.equal(allowed("MIT"), true);
    assert.equal(allowed("mit"), true);
    assert.equal(allowed("Apache-2.0"), true);
    assert.equal(allowed("MPL-2.0"), true);
  });

  test("rejects licences off the allowlist", () => {
    for (const id of [
      "GPL-3.0-only",
      "LGPL-3.0-only",
      "AGPL-3.0-only",
      "CC-BY-NC-4.0",
      "UNLICENSED",
    ]) {
      assert.equal(allowed(id), false, id);
    }
  });

  test("OR needs one allowed side", () => {
    assert.equal(allowed("(MIT OR Apache-2.0)"), true);
    assert.equal(allowed("MIT OR GPL-3.0-only"), true);
    assert.equal(allowed("GPL-3.0-only OR LGPL-3.0-only"), false);
  });

  test("AND needs both sides", () => {
    assert.equal(allowed("(MIT AND BSD-3-Clause)"), true);
    assert.equal(allowed("MIT AND GPL-3.0-only"), false);
  });

  test("AND binds tighter than OR", () => {
    assert.equal(allowed("MIT OR GPL-3.0-only AND LGPL-3.0-only"), true);
    assert.equal(allowed("GPL-3.0-only AND MIT OR LGPL-3.0-only"), false);
    assert.equal(allowed("(GPL-3.0-only OR MIT) AND LGPL-3.0-only"), false);
  });

  test("WITH is judged by the licence it modifies", () => {
    assert.equal(allowed("Apache-2.0 WITH LLVM-exception"), true);
    assert.equal(allowed("GPL-2.0-only WITH Classpath-exception-2.0"), false);
  });

  test("reports malformed expressions as errors, never as allowed", () => {
    for (const bad of [
      "",
      "(MIT",
      "MIT)",
      "MIT OR",
      "OR MIT",
      "MIT MIT",
      "MIT WITH",
      "SEE LICENSE IN x",
    ]) {
      const r = evaluateLicense(bad);
      assert.equal(r.allowed, false, bad);
      assert.notEqual(r.error, null, bad);
    }
  });
});

describe("findLicenseViolations", () => {
  test("skips the root project and workspace links", () => {
    const packages = { "": { license: "GPL-3.0-only" }, "node_modules/x": { link: true } };
    assert.deepEqual(findLicenseViolations(packages), []);
  });

  test("passes allowed packages and flags the rest with name, version and dev marker", () => {
    const packages = {
      "node_modules/ok": { version: "1.0.0", license: "MIT" },
      "node_modules/@scope/bad": { version: "2.0.0", license: "GPL-3.0-only", dev: true },
    };
    assert.deepEqual(findLicenseViolations(packages), [
      {
        name: "@scope/bad",
        version: "2.0.0",
        license: "GPL-3.0-only",
        reason: "licence is not on the allowlist",
        dev: true,
      },
    ]);
  });

  test("uses the innermost name for nested packages", () => {
    const [v] = findLicenseViolations({
      "node_modules/a/node_modules/b": { version: "1.0.0", license: "GPL-3.0-only" },
    });
    assert.equal(v?.name, "b");
  });

  test("flags missing, legacy-object and unparseable licences", () => {
    const violations = findLicenseViolations({
      "node_modules/none": { version: "1.0.0" },
      "node_modules/legacy": { version: "1.0.0", license: { type: "MIT" } },
      "node_modules/array": { version: "1.0.0", license: ["MIT"] },
      "node_modules/weird": { version: "1.0.0", license: "SEE LICENSE IN LICENSE.txt" },
    });
    assert.deepEqual(
      violations.map((v) => v.name),
      ["none", "legacy", "array", "weird"],
    );
    assert.match(violations[0]?.reason ?? "", /no license field/);
    assert.match(violations[1]?.reason ?? "", /legacy format/);
    assert.match(violations[3]?.reason ?? "", /cannot parse/);
  });

  test("honours a custom allowlist", () => {
    const packages = { "node_modules/p": { version: "1.0.0", license: "Python-2.0" } };
    assert.equal(findLicenseViolations(packages).length, 1);
    assert.equal(findLicenseViolations(packages, new Set(["python-2.0"])).length, 0);
  });

  test("allows the licences the owner approved on 2026-11-24", () => {
    const packages = {
      "node_modules/minimatch": { version: "11.0.9", license: "BlueOak-1.0.0" },
      "node_modules/tslib": { version: "2.9.1", license: "0BSD" },
    };
    assert.deepEqual(findLicenseViolations(packages), []);
  });
});

describe("check-npm-licenses.mjs", () => {
  /** @type {string[]} */
  const dirs = [];
  after(() => {
    for (const dir of dirs) rmSync(dir, { recursive: true, force: true });
  });

  /** @param {string} content */
  function lockfile(content) {
    const dir = mkdtempSync(join(tmpdir(), "audioview-lic-"));
    dirs.push(dir);
    const path = join(dir, "package-lock.json");
    writeFileSync(path, content);
    return path;
  }

  /** @param {string} path */
  function run(path) {
    const r = spawnSync(process.execPath, [script, "--lockfile", path], { encoding: "utf8" });
    return { code: r.status, text: `${r.stdout}${r.stderr}` };
  }

  test("exits 0 when every licence is allowed", () => {
    const path = lockfile(
      JSON.stringify({
        lockfileVersion: 3,
        packages: { "": {}, "node_modules/a": { version: "1.0.0", license: "MIT" } },
      }),
    );
    const r = run(path);
    assert.equal(r.code, 0, r.text);
    assert.match(r.text, /1 packages checked/);
  });

  test("exits 1 and names the offending package", () => {
    const path = lockfile(
      JSON.stringify({
        lockfileVersion: 3,
        packages: { "node_modules/evil": { version: "9.9.9", license: "GPL-3.0-only" } },
      }),
    );
    const r = run(path);
    assert.equal(r.code, 1, r.text);
    assert.match(r.text, /evil@9\.9\.9/);
  });

  test("exits 2 for a missing file, bad JSON, or a lockfile without packages", () => {
    assert.equal(run(join(tmpdir(), "audioview-no-such-lockfile.json")).code, 2);
    assert.equal(run(lockfile("{ not json")).code, 2);
    assert.equal(run(lockfile(JSON.stringify({ lockfileVersion: 1, dependencies: {} }))).code, 2);
  });
});
