//! The re-open guard (D.3). Pure: no window, no clock of its own.
//!
//! Clicking the tray icon while the panel is open first takes focus from the panel, which closes
//! it; tray-icon then delivers the button-up, which would open it again. A command that arrives
//! right after a focus-loss close, with the pointer on the icon, is therefore ignored: the click
//! that closed the panel must not reopen it.

use std::time::{Duration, Instant};

use super::place::{PxPos, PxRect, contains};

/// How long after a focus-loss close a click on the icon is treated as the same click.
pub(crate) const WINDOW: Duration = Duration::from_millis(400);

/// May a `Panel` or `Toggle` command open the panel now?
///
/// `last_close` is when the panel last closed because it lost focus.
pub(crate) fn should_open(
    now: Instant,
    last_close: Option<Instant>,
    cursor: PxPos,
    icon: PxRect,
) -> bool {
    let Some(closed) = last_close else {
        return true;
    };
    let recent = now.saturating_duration_since(closed) < WINDOW;
    !(recent && contains(icon, cursor))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: PxRect = PxRect {
        x: 1700,
        y: 1040,
        w: 24,
        h: 40,
    };
    const ON: PxPos = PxPos { x: 1710, y: 1050 };
    const OFF: PxPos = PxPos { x: 300, y: 300 };

    #[test]
    fn a_click_on_the_icon_right_after_a_focus_loss_close_stays_closed() {
        let closed = Instant::now();
        let soon = closed + Duration::from_millis(150);
        assert!(!should_open(soon, Some(closed), ON, ICON));
    }

    #[test]
    fn a_later_click_opens_it_again() {
        let closed = Instant::now();
        assert!(should_open(
            closed + Duration::from_millis(600),
            Some(closed),
            ON,
            ICON
        ));
    }

    #[test]
    fn a_cursor_off_the_icon_always_opens() {
        let closed = Instant::now();
        let soon = closed + Duration::from_millis(50);
        assert!(should_open(soon, Some(closed), OFF, ICON));
    }

    #[test]
    fn without_a_recorded_close_it_opens() {
        assert!(should_open(Instant::now(), None, ON, ICON));
    }

    #[test]
    fn a_clock_that_runs_backwards_does_not_panic() {
        let closed = Instant::now() + Duration::from_secs(1);
        assert!(!should_open(Instant::now(), Some(closed), ON, ICON));
    }
}
