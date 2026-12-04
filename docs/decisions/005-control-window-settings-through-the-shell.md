# 005. Settings live in the shell: the control window sets them, the overlay applies them

- Status: accepted
- Date: 2026-12-04

## Context

M1 adds the control window (CLAUDE.md §7.2), a React page in its own Tauri window, with one setting: the visual delay (§4.4, 0 to 500 ms). The overlay page has to apply it live. The two windows could talk directly with events, or through the shell. Settings will be saved as versioned JSON in the app data directory later (M5), and the overlay page can reload (dev) and must come back with the right value.

## Decision

- The shell owns every setting. The control page calls the `set_visual_delay` command; the shell validates it against its own range (`control.rs`, the one place the limits are written), stores it, records it in the run report, and emits a `delay-state` event to the overlay window. The control page reads the limits from `get_control_state` rather than repeating them.
- The overlay page asks for the current value at startup (`get_overlay_state`) and listens for the event, so a reload starts with the right value.
- The control window is the app's main window: closing it quits the app, so the overlay is never left running without its controls.
- The control page uses React with no Vite plugin (JSX is compiled from `tsconfig.json`) and no inline styles or scripts, so the strict CSP stays as it is. The control window needs no Tauri capability: it only calls app commands.
- A `--delay-self-test` option makes the control page move its own slider through a real DOM `input` event, which exercises the whole path without anyone clicking.

## Consequences

- Persisting settings in M5 is one place to change: the shell.
- Every setting follows the same pattern (command in, event out, value in the startup state). Adding the next control is mechanical.
- No React fast refresh in development; a change reloads the control page.
- The delay only affects live audio. The synthetic timeline source has no delay, which is fine because it is for checks and the browser dev mode.
