//! WASAPI loopback capture: the system mix and, later, one chosen app (CLAUDE.md §5).
//! This is the only crate where `unsafe` is allowed (G9), and every block needs a
//! `// SAFETY:` comment. The capture callback must never allocate, lock, log or block (§8.2).
//!
//! Placeholder crate from M0. The spike code arrives with S2.
