# 001. Keep the WebView2 renderer despite the measured GPU cost

- Status: accepted
- Date: 2026-11-30

## Context

Spike S1 (`docs/spikes/S1-overlay.md`) showed that the Tauri v2 + WebView2 overlay meets every functional requirement: transparency, click-through, topmost, 60 fps WebGL2 with premultiplied alpha, DPI and multi-monitor, hotkeys, and auto-exit. On the owner's machine (Intel integrated GPU), a full-screen overlay at 60 fps costs 45 to 66 % of the GPU in total (app plus Windows' compositor), against the §8.1 target of under 10 %. About 44 points of that is the floor of presenting a transparent full-screen web surface, not our drawing.

The options put to the owner were: (A) accept S1 and carry GPU cost into later work; (B) spend more spike time now on frame-rate, region-size and native-renderer measurements; (C) revise the §8.1 budget now.

## Decision

Option A, chosen by the owner on 2026-11-30. Keep WebView2 + WebGL2 as the renderer and continue with M0 and the milestones. Settle the GPU cost at a later stage, which may be after the application is otherwise complete. The renderer stays decoupled behind `FeatureFrame` so that a native fallback remains possible.

## Consequences

- Development continues on the locked architecture with no rework.
- GPU cost is the top known risk. Levers to build and measure later: lower frame rate when calm or silent (§7.2 idle throttling), render scale (half resolution measured at about -17 points), smaller overlay regions, and WebView2/ANGLE settings.
- M5's acceptance line ("budgets in §8.1 met") is in tension with this decision for the GPU budget. CLAUDE.md is unchanged so far: rewording §8.1 or §12 is a rules change for the owner to approve.
