//! The control window (CLAUDE.md §7.2): an ordinary window with a React page (`ui/control.html`)
//! that changes settings of the overlay while it runs. In M1 it has one control, the visual
//! delay (§4.4).

use std::ops::RangeInclusive;

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};

/// Label of the control window.
pub const WINDOW_LABEL: &str = "control";
const WINDOW_TITLE: &str = "AudioView controls";
/// Size of the control window in logical pixels.
const WINDOW_SIZE: (f64, f64) = (440.0, 360.0);
const WINDOW_MIN_SIZE: (f64, f64) = (360.0, 300.0);

/// Allowed visual delay, milliseconds (§4.4: 0 to 500, default 0).
pub const VISUAL_DELAY_RANGE_MS: RangeInclusive<u32> = 0..=500;
/// Slider step, milliseconds. Fine enough to line the picture up with Bluetooth audio.
pub const VISUAL_DELAY_STEP_MS: u32 = 5;

/// Checks a requested visual delay against [`VISUAL_DELAY_RANGE_MS`].
pub fn validate_delay(ms: u32) -> Result<u32, String> {
    if VISUAL_DELAY_RANGE_MS.contains(&ms) {
        Ok(ms)
    } else {
        Err(format!(
            "visual delay must be between {} and {} ms, got {ms}",
            VISUAL_DELAY_RANGE_MS.start(),
            VISUAL_DELAY_RANGE_MS.end()
        ))
    }
}

/// Opens the control window. It is a normal window: decorated, resizable, focusable, not
/// topmost. It does not appear in the overlay's way because the overlay is click-through.
pub fn create_window(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App("control.html".into()))
        .title(WINDOW_TITLE)
        .inner_size(WINDOW_SIZE.0, WINDOW_SIZE.1)
        .min_inner_size(WINDOW_MIN_SIZE.0, WINDOW_MIN_SIZE.1)
        .build()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_whole_range_and_nothing_else() {
        assert_eq!(validate_delay(0), Ok(0));
        assert_eq!(validate_delay(250), Ok(250));
        assert_eq!(validate_delay(500), Ok(500));
        assert!(
            validate_delay(501)
                .unwrap_err()
                .contains("between 0 and 500")
        );
        assert!(validate_delay(u32::MAX).is_err());
    }

    #[test]
    fn the_step_divides_the_range() {
        assert_eq!(VISUAL_DELAY_RANGE_MS.end() % VISUAL_DELAY_STEP_MS, 0);
    }
}
