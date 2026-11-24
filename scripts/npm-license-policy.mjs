// @ts-check
/**
 * The npm side of the CLAUDE.md section 9 licence policy, as pure functions so it can be tested
 * without npm. `check-npm-licenses.mjs` applies it to the packages listed in a package-lock.json.
 *
 * Licence expressions follow SPDX: `A OR B` is fine when either side is allowed, `A AND B` needs
 * both, and `A WITH exception` is judged by `A` (an exception only adds permissions).
 */

/**
 * SPDX identifiers allowed by CLAUDE.md section 9, lower-cased for case-insensitive matching.
 * MPL-2.0 is allowed only as an unmodified dependency, which holds for anything from npm.
 * BlueOak-1.0.0 and 0BSD were added on 2026-11-24 with the owner's approval (minimatch, tslib).
 */
export const ALLOWED_LICENSES = new Set([
  "mit",
  "apache-2.0",
  "bsd-2-clause",
  "bsd-3-clause",
  "isc",
  "zlib",
  "cc0-1.0",
  "bsl-1.0",
  "blueoak-1.0.0",
  "0bsd",
  "unicode-3.0",
  "unicode-dfs-2016",
  "mpl-2.0",
]);

/** SPDX operator keywords, which are never licence identifiers. */
const KEYWORDS = new Set(["AND", "OR", "WITH"]);

/**
 * @param {string} expression an SPDX licence expression
 * @param {ReadonlySet<string>} [allowed] lower-case SPDX ids to accept
 * @returns {{ allowed: boolean, error: string | null }} `error` is set when the expression
 *   cannot be parsed, in which case `allowed` is false
 */
export function evaluateLicense(expression, allowed = ALLOWED_LICENSES) {
  const tokens = expression.match(/\(|\)|[^\s()]+/g) ?? [];
  let pos = 0;

  /** @returns {string | undefined} */
  const peekKeyword = () => tokens[pos]?.toUpperCase();

  /** @returns {boolean} */
  function parseTerm() {
    const token = tokens[pos++];
    if (token === undefined) {
      throw new SyntaxError("unexpected end of expression");
    }
    if (token === "(") {
      const inner = parseOr();
      if (tokens[pos++] !== ")") {
        throw new SyntaxError("missing closing parenthesis");
      }
      return inner;
    }
    if (token === ")" || KEYWORDS.has(token.toUpperCase())) {
      throw new SyntaxError(`unexpected "${token}"`);
    }
    if (peekKeyword() === "WITH") {
      pos++;
      if (tokens[pos++] === undefined) {
        throw new SyntaxError("WITH needs an exception identifier");
      }
    }
    return allowed.has(token.toLowerCase());
  }

  /** @returns {boolean} */
  function parseAnd() {
    let result = parseTerm();
    while (peekKeyword() === "AND") {
      pos++;
      const right = parseTerm();
      result = result && right;
    }
    return result;
  }

  /** @returns {boolean} */
  function parseOr() {
    let result = parseAnd();
    while (peekKeyword() === "OR") {
      pos++;
      const right = parseAnd();
      result = result || right;
    }
    return result;
  }

  try {
    const result = parseOr();
    if (pos !== tokens.length) {
      throw new SyntaxError(`unexpected "${tokens[pos]}"`);
    }
    return { allowed: result, error: null };
  } catch (error) {
    return { allowed: false, error: error instanceof Error ? error.message : String(error) };
  }
}

/**
 * @typedef {{ version?: string, license?: unknown, dev?: boolean, link?: boolean }} LockPackage
 * @typedef {{ name: string, version: string, license: string, reason: string, dev: boolean }} LicenseViolation
 */

/**
 * @param {Record<string, LockPackage>} packages the `packages` object of a lockfileVersion 2/3 file
 * @param {ReadonlySet<string>} [allowed] lower-case SPDX ids to accept
 * @returns {LicenseViolation[]}
 */
export function findLicenseViolations(packages, allowed = ALLOWED_LICENSES) {
  /** @type {LicenseViolation[]} */
  const violations = [];
  for (const [path, pkg] of Object.entries(packages)) {
    // "" is the project itself; `link` entries point at a workspace package that has its own entry.
    if (path === "" || pkg.link === true) {
      continue;
    }
    const marker = "node_modules/";
    const at = path.lastIndexOf(marker);
    const name = at === -1 ? path : path.slice(at + marker.length);
    const base = { name, version: pkg.version ?? "?", dev: pkg.dev === true };

    if (pkg.license === undefined) {
      violations.push({ ...base, license: "(none)", reason: "no license field in the lockfile" });
    } else if (typeof pkg.license !== "string") {
      violations.push({
        ...base,
        license: JSON.stringify(pkg.license),
        reason: "license is not an SPDX string (legacy format)",
      });
    } else {
      const { allowed: ok, error } = evaluateLicense(pkg.license, allowed);
      if (error !== null) {
        violations.push({
          ...base,
          license: pkg.license,
          reason: `cannot parse licence expression (${error})`,
        });
      } else if (!ok) {
        violations.push({
          ...base,
          license: pkg.license,
          reason: "licence is not on the allowlist",
        });
      }
    }
  }
  return violations;
}
