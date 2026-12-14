# Dependencies

Every dependency, with its licence and why it is here (CLAUDE.md §9). Licences must be verified with `cargo deny` (Rust) or a license-checker (npm) the first time a dependency is used; add the date of that check.
Allowed: MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, CC0-1.0, BSL-1.0, BlueOak-1.0.0, 0BSD, Unicode licences. MPL-2.0 only as an unmodified dependency. Not allowed: GPL, AGPL, LGPL, CC BY-NC, unclear terms.

The policy lives in `deny.toml` and is enforced by `cargo deny check` (licences, advisories, bans, sources). It is restricted to the `x86_64-pc-windows-msvc` target, so Linux/macOS-only crates are not vetted.

## Rust

Direct dependencies of `src-tauri` (the app shell). Add a row here in the same change that adds a crate. `cargo deny check` covers the whole tree, 299+ crates on the Windows target.

| Crate | Version | Licence | Purpose | Why chosen | Licence verified (date, tool) |
|---|---|---|---|---|---|
| tauri | 2.12.7 | Apache-2.0 OR MIT | App shell: windows, IPC, webview | Locked decision (§3) | 2026-11-25, cargo-deny 0.22.0 |
| tauri-build | 2.7.6 | Apache-2.0 OR MIT | Build script (manifest, icon, ACL schemas) | Required by tauri | 2026-11-25, cargo-deny 0.22.0 |
| tauri-plugin-global-shortcut | 2.4.1 | Apache-2.0 OR MIT | Escape hotkeys for the overlay (G16) | Official Tauri plugin | 2026-11-25, cargo-deny 0.22.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | JSON for the run report, IPC values and FeatureFrames | Standard. Raised from 1.0.154 on 2026-12-07 for RUSTSEC-2026-0649 and -0650 (`RawValue` from a `Map`, stack overflow on deeply nested untrusted input); we use neither, but `cargo deny` failed on them | 2026-12-07, cargo-deny 0.22.0 |
| serde (viz-features) | 1.0.230 (raised from 1.0.229 on 2026-12-14, with `serde_core` and `serde_derive`, because 1.0.229 was yanked; `pin-project-lite` 0.2.18 to 0.2.19 for the same reason) | MIT OR Apache-2.0 | Serializing FeatureFrame to JSON (ADR 002) | Standard | 2026-11-30, cargo-deny 0.22.0 |
| ts-rs (viz-features) | 12.0.1 | MIT | Generates the TypeScript types in `ui/src/shared` (§14) | Named in §4.3 | 2026-11-30, cargo-deny 0.22.0 |
| serde_json (viz-features, dev only) | 1.0.157 (same locked version) | MIT OR Apache-2.0 | Frame-format tests | Standard | 2026-12-07, cargo-deny 0.22.0 |
| realfft (viz-dsp) | 3.5.1 | MIT | Real-input FFT for the STFT (§6.1) | Named in §6.1; wraps rustfft (MIT OR Apache-2.0) | 2026-12-01, cargo-deny 0.22.0 |
| thiserror (viz-dsp) | 2.0.21 | MIT OR Apache-2.0 | `ConfigError` | §14 convention | 2026-12-01, cargo-deny 0.22.0 |
| criterion (viz-dsp, dev only, no default features) | 0.8.2 | Apache-2.0 OR MIT | Hot-path benchmark (§14) | Named in §14 | 2026-12-01, cargo-deny 0.22.0 |
| wasapi (viz-capture) | 0.28.0 | MIT | WASAPI loopback and process-loopback capture; **in the capture path** | Named in §5 | 2026-11-30, cargo-deny 0.22.0 |
| windows-version (viz-capture) | 0.100.0 | MIT OR Apache-2.0 | Windows build number for the per-app capture check | Tiny official windows-rs crate | 2026-11-30, cargo-deny 0.22.0 |
| thiserror (viz-capture) | 2.0.21 | MIT OR Apache-2.0 | Library error type | §14 convention | 2026-11-30, cargo-deny 0.22.0 |
| sysinfo (viz-capture, dev only) | 0.40.4 | MIT | Process lookup in the S2 example | Named in §9 | 2026-11-30, cargo-deny 0.22.0 |
| rtrb (viz-capture) | 0.4.1 | MIT OR Apache-2.0 | Lock-free SPSC ring from the capture thread to the analysis thread; **in the capture path** (ADR 003) | Named in §4.2; chunk API writes a whole packet without allocating | 2026-12-01, cargo-deny 0.22.0 |
| thiserror (viz-engine) | 2.0.21 | MIT OR Apache-2.0 | `EngineError` | §14 convention | 2026-12-01, cargo-deny 0.22.0 |
| hound (viz-cli) | 3.5.1 | Apache-2.0 | Reads and writes WAV files for `synth` and `analyze`; offline only, not in the capture path | Named in §3 and the planned list; no dependencies of its own | 2026-12-08, cargo-deny 0.22.0 |
| clap (viz-cli) | 4.6.10 | MIT OR Apache-2.0 | Command line parsing for `viz-cli` (derive feature). Brings `clap_derive`, `anstream`, `anstyle-parse`, `anstyle-query`, `anstyle-wincon`, `colorchoice`, `is_terminal_polyfill`, `once_cell_polyfill`, `utf8parse` (all MIT OR Apache-2.0) | De facto standard; gives `--help` and error messages for free | 2026-12-08, cargo-deny 0.22.0 |
| anyhow (viz-cli, binary only) | 1.0.105 | MIT OR Apache-2.0 | Error context in `main.rs` | §14: `anyhow` only in binaries | 2026-12-08, cargo-deny 0.22.0 |
| symphonia (viz-cli) | 0.6.1, features `mp3`, `aac`, `isomp4`, `alac` on top of the defaults (flac, ogg, vorbis, wav, pcm, mkv) | MPL-2.0, **unmodified** (§9) | Decodes mp3, m4a (AAC), flac and ogg files for `viz-cli analyze`, so the owner's real tracks in the gitignored `local-corpus/` can be analysed offline (G11). Offline tool only: not in the capture or real-time path, never linked into the app. Brings 14 `symphonia-*` crates (all MPL-2.0) and `extended` (MIT), `lazy_static` and `regex-lite` (MIT OR Apache-2.0) | Named in §3 as the decoder for offline tools; pure Rust, no FFmpeg (§3) | 2026-12-14, cargo-deny 0.22.0 (licences ok) |
| thiserror (viz-cli) | 2.0.21 | MIT OR Apache-2.0 | `WavError`, `WriteError` | §14 convention | 2026-12-08, cargo-deny 0.22.0 |
| serde / serde_json (viz-cli) | 1.0.230 / 1.0.157 (same locked versions) | MIT OR Apache-2.0 | Feature JSON, truth JSON and golden summaries | Already in the build for viz-features | 2026-12-08, cargo-deny 0.22.0 |

No HTTP or TLS crate (`reqwest`, `hyper`, `rustls`, `openssl`, `ring`) is in the Windows build graph of `audioview`, checked on 2026-11-25 with `cargo tree -p audioview --target x86_64-pc-windows-msvc -i <crate>`. `tokio` is, through Tauri. The lockfile does list `reqwest` and `hyper` for other platforms or features, which do not apply to our Windows-only build.

## npm

All in `ui/`. Everything below is dev-only (does not ship) except `@tauri-apps/api`, which is bundled into the renderer. Licences are checked from the lockfile by `node scripts/check-npm-licenses.mjs` (also `npm --prefix ui run licenses`), which applies the §9 allowlist to every package, not just the ones listed here.

| Package | Version | Licence | Purpose | Why chosen | Licence verified (date, tool) |
|---|---|---|---|---|---|
| @tauri-apps/api | 2.12.5 | Apache-2.0 OR MIT | `invoke` and event listening from the page | Official Tauri JS API; minor version matches the `tauri` crate | 2026-11-25, check-npm-licenses |
| vite | 8.3.8 | MIT | Dev server and bundler | Locked decision (§3) | 2026-11-24, check-npm-licenses |
| typescript | 6.0.3 | Apache-2.0 | Type checking (`strict`) | §14 | 2026-11-24, check-npm-licenses |
| vitest | 5.1.1 | MIT | Unit tests | §10, shares Vite's config | 2026-11-24, check-npm-licenses |
| eslint | 10.15.0 | MIT | Linting | §14 | 2026-11-24, check-npm-licenses |
| @eslint/js | 10.0.1 | MIT | ESLint recommended rules | Part of the ESLint setup | 2026-11-24, check-npm-licenses |
| typescript-eslint | 8.74.0 | MIT | Type-aware lint rules, bans `any` | §14 | 2026-11-24, check-npm-licenses |
| eslint-config-prettier | 10.1.8 | MIT | Turns off rules that fight Prettier | Part of the ESLint setup | 2026-11-24, check-npm-licenses |
| globals | 17.14.0 | MIT | Browser/Node global names for ESLint | Part of the ESLint setup | 2026-11-24, check-npm-licenses |
| prettier | 3.10.1 | MIT | Formatting (`ui/` and `scripts/`) | §14 | 2026-11-24, check-npm-licenses |
| @types/node | 26.6.6 | MIT | Node typings for config and `scripts/` | Needed to type-check `scripts/` | 2026-11-24, check-npm-licenses |
| react | 19.3.1 | MIT | Control window UI (the renderer window has no framework, §3); **ships in the control page bundle** | Locked decision (§3) | 2026-12-04, check-npm-licenses |
| react-dom | 19.3.1 | MIT | Mounts React in the control window; `react-dom/server` is also used by the control tests | Part of React | 2026-12-04, check-npm-licenses |
| @types/react | 19.3.3 | MIT | Types for React (dev only) | `strict` TypeScript (§14) | 2026-12-04, check-npm-licenses |
| playwright-core | 1.65.1 (published 2026-11-13) | Apache-2.0 | Frame harness (`npm run frames`, dev only): drives the already installed Microsoft Edge to step the renderer page and take pictures of it. `-core` has no dependencies and no install step, so nothing is downloaded; the full `playwright` package would add browser downloads | Owner approved Playwright with Edge (M2 start); `-core` is the part that is needed | 2026-12-09, check-npm-licenses |
| @types/react-dom | 19.3.0 | MIT | Types for React DOM (dev only) | `strict` TypeScript (§14) | 2026-12-04, check-npm-licenses |

`@vitejs/plugin-react` is deliberately not used: Vite compiles JSX itself from `"jsx": "react-jsx"` in `tsconfig.json`, and the plugin's dev-mode inline preamble script would need `'unsafe-inline'` in the dev CSP. The cost is no React fast refresh (a full reload instead).

`npm audit` (2026-12-04): 0 vulnerabilities in production dependencies; 1 critical in the dev-only `cross-spawn` (7.0.0 to 7.0.6, pulled in by tooling, never shipped), fixable with `npm audit fix`. Not applied in the React task; see the task 7 report.

Whole lockfile on 2026-11-24 (165 packages, all dev-only): 121 MIT, 15 Apache-2.0, 12 MPL-2.0 (`lightningcss` and its platform binaries, pulled in by Vite, used unmodified), 6 BSD-2-Clause, 6 ISC, 2 BSD-3-Clause, plus three packages under licences that were not on the §9 list. The owner approved adding **BlueOak-1.0.0** and **0BSD** to the allowlist on 2026-11-24 (CLAUDE.md §9 and `scripts/npm-license-policy.mjs`; `deny.toml` is unchanged because no Rust crate has needed them yet):

| Package | Licence | Pulled in by |
|---|---|---|
| minimatch 11.0.9 | BlueOak-1.0.0 | `eslint`, `@eslint/config-array`, `@typescript-eslint/typescript-estree` (checked with `npm ls`) |
| @isaacs/nonrecursive-glob-match 1.1.0 | BlueOak-1.0.0 | `minimatch` |
| tslib 2.9.1 | 0BSD | optional only: `@emnapi/*` and `@tybys/wasm-util` (WebAssembly fallbacks); not installed on this Windows machine, but present in the lockfile |

## CI actions

GitHub Actions used by `.github/workflows/ci.yml`. They do not ship in the app, but §9 is still applied. All are pinned to commit SHAs; licences were read from each repository's LICENSE file on 2026-11-30.

| Action | Version (SHA) | Licence |
|---|---|---|
| actions/checkout | v7.0.1 (`3d3c42e5`) | MIT |
| actions/setup-node | v7.1.0 (`949feb24`) | MIT |
| actions/cache | v6.1.0 (`55cc8345`) | MIT |
| taiki-e/install-action | v2.90.11 (`073e1fd0`) | Apache-2.0 OR MIT |

Not used: `Swatinem/rust-cache`, which is LGPL-3.0; `actions/cache` does the same job.

## Pre-check of planned Rust dependencies (2026-11-24)

Not added to the repo. These are the crates CLAUDE.md names or that M0/M1 will almost certainly need, resolved together in a throwaway project and checked with our real `deny.toml` using `cargo-deny 0.22.0`. Versions are the latest at that date. The real check still has to be repeated, and the table above filled in, when each crate is actually added.

| Crate | Version | Licence expression | Planned for |
|---|---|---|---|
| tauri | 2.12.7 | Apache-2.0 OR MIT | App shell (S1, S3) |
| tauri-build | 2.7.6 | Apache-2.0 OR MIT | `src-tauri` build script |
| tauri-plugin-global-shortcut | 2.4.1 | Apache-2.0 OR MIT | Escape hotkey (G16, S1) |
| wasapi | 0.27.0 | MIT | `viz-capture` (S2); in the capture path |
| ts-rs | 12.0.1 | MIT | Generated TS types (§4.3) |
| serde / serde_json | 1.0.229 / 1.0.154 | MIT OR Apache-2.0 | Serialization |
| thiserror / anyhow | 2.0.21 / 1.0.105 | MIT OR Apache-2.0 | Errors (§14) |
| rustfft / realfft | 6.4.1 / 3.5.1 | MIT OR Apache-2.0 / MIT | STFT (M1) |
| rtrb / ringbuf | 0.4.1 / 0.6.0 | MIT OR Apache-2.0 | SPSC ring buffer, pick one (M1) |
| hound | 3.5.1 | Apache-2.0 | WAV decoding, offline tools |
| symphonia | 0.6.1 | MPL-2.0 | mp3/flac decoding, offline tools |
| sysinfo | 0.40.4 | MIT | Named in §9; use not decided |
| clap | 4.6.9 | MIT OR Apache-2.0 | `viz-cli` |
| criterion | 0.8.2 | Apache-2.0 OR MIT | DSP benchmarks (dev only) |

Result for the whole resolved tree (299 crates on the Windows target): `advisories ok, bans ok, licenses ok, sources ok`, with no exceptions needed.

- Licences seen: MIT, Apache-2.0, BSD-3-Clause (brotli), CC0-1.0, MIT-0, 0BSD, Unlicense, Zlib, Unicode-3.0, MPL-2.0. Every crate either uses an allowed licence or offers an allowed alternative through an `OR` expression.
- MPL-2.0 crates (16): `symphonia` and its sub-crates, plus `cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext` and `selectors`, which Tauri pulls in. All are consumed unmodified from crates.io, as §9 requires.
- By name, no HTTP client or TLS crate (`reqwest`, `hyper`, `rustls`, `openssl`, `ring`) is in the tree. `tokio` is, via Tauri. This was a name check only, with default features, and it does not replace the G5 review of what the app actually does.
- Seven crates appear in two versions each (`getrandom`, `hashbrown`, `indexmap`, `keyboard-types`, `miniz_oxide`, `syn`, `windows-sys`). `deny.toml` only warns about duplicates.
- Allowed licences not matched by any crate in this tree: BSD-2-Clause, BSL-1.0, ISC, Unicode-DFS-2016. They stay on the allowlist because §9 allows them.
