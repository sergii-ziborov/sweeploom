//! Focus handling of the panel (D.3), copied from the Quick Fill picker's `claim_focus` and made
//! pure so it can be tested without a window.
//!
//! Windows may refuse a focus request, so the panel asks again for about a second (ten tries
//! 100 ms apart). Once it had the keyboard, losing it closes the panel, like a menu. If focus never
//! came, the panel closes after 8 s with no pointer over it.

use std::time::Duration;

/// Focus requests before giving up on getting the keyboard.
pub(crate) const TRIES: u8 = 10;
/// Time between requests.
pub(crate) const RETRY: Duration = Duration::from_millis(100);
/// How long a panel that never got focus stays open without a pointer over it.
pub(crate) const GIVE_UP: Duration = Duration::from_secs(8);

/// The panel's focus bookkeeping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Focus {
    /// The panel held the keyboard at least once.
    had: bool,
    /// Requests sent so far.
    tries: u8,
}

/// What to do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Nothing.
    Wait,
    /// Ask the OS for focus again.
    Ask,
    /// Focus was ours and is gone: close (and remember it, for the re-open guard).
    Lost,
    /// Focus never came and nobody uses the panel: close.
    GiveUp,
}

impl Focus {
    /// Decide this frame's step. `open_for` is how long the panel has been open; `pointer_over`
    /// is whether the pointer is over it.
    pub(crate) fn decide(
        &mut self,
        has_focus: bool,
        open_for: Duration,
        pointer_over: bool,
    ) -> Step {
        if has_focus {
            self.had = true;
            return Step::Wait;
        }
        if self.had {
            return Step::Lost;
        }
        if self.tries < TRIES {
            self.tries += 1;
            return Step::Ask;
        }
        if open_for >= GIVE_UP && !pointer_over {
            return Step::GiveUp;
        }
        Step::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_millis(50);

    #[test]
    fn it_asks_up_to_ten_times_before_it_waits() {
        let mut focus = Focus::default();
        for _ in 0..TRIES {
            assert_eq!(focus.decide(false, SOON, true), Step::Ask);
        }
        assert_eq!(focus.decide(false, SOON, true), Step::Wait);
    }

    #[test]
    fn losing_focus_after_having_it_closes() {
        let mut focus = Focus::default();
        assert_eq!(focus.decide(true, SOON, true), Step::Wait);
        assert_eq!(focus.decide(false, SOON, true), Step::Lost);
    }

    #[test]
    fn never_getting_focus_closes_after_eight_seconds_without_a_pointer() {
        let mut focus = Focus::default();
        for _ in 0..TRIES {
            let _ = focus.decide(false, SOON, false);
        }
        assert_eq!(
            focus.decide(false, Duration::from_secs(7), false),
            Step::Wait
        );
        assert_eq!(focus.decide(false, GIVE_UP, true), Step::Wait);
        assert_eq!(focus.decide(false, GIVE_UP, false), Step::GiveUp);
    }
}
