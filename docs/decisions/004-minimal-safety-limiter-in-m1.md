# 004. A minimal SafetyLimiter in M1, ahead of the full one in M5

- Status: accepted
- Date: 2026-12-01

## Context

M1 ships the first audio-driven visual, a bass glow that brightens large parts of the screen on every kick. Guardrail G15 says all full-screen and large-area brightness changes go through the SafetyLimiter and that no visual may bypass it, but the milestone plan puts the SafetyLimiter in M5. A bass line in 16th notes would otherwise make the overlay flash 4 to 8 times per second, above the WCAG 2.3.1 limit of 3.

## Decision

Build a minimal limiter now (`ui/src/renderer/safety-limiter.ts`) and route the bass glow through it:

- It works on one 0-1 brightness value per visual, standing in for the luminance change that visual can cause.
- A change of at least `flashDelta` (0.1) in either direction is half a flash. At most `maxFlashesPerSecond` (3) flashes, so 6 such changes, may happen in any one second.
- Smaller changes always pass.
- When the budget is spent, the output is held just short of another counted change until the oldest one leaves the window.
- A flash-stress test feeds a 10 Hz full-range strobe, both raw and through an envelope, and counts the flashes in the output independently.

## Consequences

- Beats up to 180 BPM (6 changes per second) pass untouched. Faster pulsing is flattened rather than strobed. On the 120 BPM synthetic timeline the limiter held back 0 frames.
- The brightness proxy is approximate. The glow peaks at 0.7 opacity, and the real luminance change depends on the desktop behind the overlay. Treating 0.1 of glow as a 10% luminance change is conservative over dark backgrounds, and roughly right over mid-grey ones.
- Still for M5: the user-visible "Reduce flashing/motion" setting, red-flash handling, a per-frame cap on luminance change, and checking the limiter with measured on-screen luminance. Every later large-area effect must use this limiter, or its M5 successor, from the start.
