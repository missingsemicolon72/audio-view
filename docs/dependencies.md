# Dependencies

Every dependency, with its licence and why it is here (CLAUDE.md §9). Licences must be verified with `cargo deny` (Rust) or a license-checker (npm) the first time a dependency is used; add the date of that check.
Allowed: MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, CC0-1.0, BSL-1.0, Unicode licences. MPL-2.0 only as an unmodified dependency. Not allowed: GPL, AGPL, LGPL, CC BY-NC, unclear terms.

The policy lives in `deny.toml` and is enforced by `cargo deny check` (licences, advisories, bans, sources). It is restricted to the `x86_64-pc-windows-msvc` target, so Linux/macOS-only crates are not vetted.

## Rust

Nothing beyond the workspace crates yet (`viz-features`, `viz-capture`). Add a row here in the same change that adds a crate.

| Crate | Version | Licence | Purpose | Why chosen | Licence verified (date, tool) |
|---|---|---|---|---|---|

## npm

| Package | Version | Licence | Purpose | Why chosen | Licence verified (date, tool) |
|---|---|---|---|---|---|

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
