//! When a removal locks the PC. Pure: no clock, no OS, no egui.

use std::time::{Duration, Instant};

/// A removal this soon after "Safely Remove" (a query-remove) is the user's own eject.
pub(crate) const SAFE_REMOVE_WINDOW: Duration = Duration::from_secs(30);
/// USB re-enumeration right after a resume (or a display-on on Modern Standby) is not a removal.
pub(crate) const RESUME_GRACE: Duration = Duration::from_secs(15);

/// Which Windows signal tells us the key is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ArmSignal {
    /// The volume interface disappears (a USB stick pulled out).
    #[default]
    Interface,
    /// Only the medium goes (a card pulled from a reader): a media event.
    Media,
}

impl ArmSignal {
    /// "drive removal" or "card removal (media event)".
    pub(crate) fn fires_on(self) -> &'static str {
        match self {
            Self::Interface => "drive removal",
            Self::Media => "card removal (media event)",
        }
    }
}

/// Everything `decide` looks at.
pub(crate) struct LockInputs {
    pub master: bool,
    pub armed: bool,
    pub test_mode: bool,
    pub skip_safe_remove: bool,
    pub query_remove_at: Option<Instant>,
    pub resumed_at: Option<Instant>,
    /// The console display turned on (`GUID_CONSOLE_DISPLAY_STATE` 0 to 1).
    pub display_on_at: Option<Instant>,
    pub session_locked: bool,
    pub now: Instant,
}

/// What to do with one removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LockDecision {
    /// Lock the PC now.
    Lock,
    /// Test mode: show the notice, lock nothing.
    Notice,
    /// Do nothing, for this reason.
    Skip(&'static str),
}

fn within(at: Option<Instant>, now: Instant, window: Duration) -> bool {
    at.is_some_and(|at| {
        now.checked_duration_since(at)
            .is_some_and(|age| age <= window)
    })
}

/// Decide what one removal of a drive does.
pub(crate) fn decide(inputs: &LockInputs) -> LockDecision {
    let now = inputs.now;
    if !inputs.master {
        return LockDecision::Skip("key drives are turned off in Settings");
    }
    if !inputs.armed {
        return LockDecision::Skip("the drive was not armed");
    }
    if inputs.session_locked {
        return LockDecision::Skip("Windows is already locked");
    }
    if inputs.skip_safe_remove && within(inputs.query_remove_at, now, SAFE_REMOVE_WINDOW) {
        return LockDecision::Skip("removed with Safely Remove Hardware");
    }
    if within(inputs.resumed_at, now, RESUME_GRACE)
        || within(inputs.display_on_at, now, RESUME_GRACE)
    {
        return LockDecision::Skip("the PC just woke up");
    }
    if inputs.test_mode {
        LockDecision::Notice
    } else {
        LockDecision::Lock
    }
}

/// The sentence Simulate removal shows.
pub(crate) fn simulation_text(decision: LockDecision, signal: ArmSignal) -> String {
    match decision {
        LockDecision::Lock | LockDecision::Notice => format!(
            "Simulation: this PC would lock (signal: {}).",
            signal.fires_on()
        ),
        LockDecision::Skip(reason) => format!("Simulation: no lock \u{2014} {reason}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn armed(now: Instant) -> LockInputs {
        LockInputs {
            master: true,
            armed: true,
            test_mode: false,
            skip_safe_remove: false,
            query_remove_at: None,
            resumed_at: None,
            display_on_at: None,
            session_locked: false,
            now,
        }
    }

    #[test]
    fn an_armed_removal_locks_and_an_unarmed_one_does_not() {
        let now = Instant::now();
        assert_eq!(decide(&armed(now)), LockDecision::Lock);
        let loose = LockInputs {
            armed: false,
            ..armed(now)
        };
        assert!(matches!(decide(&loose), LockDecision::Skip(_)));
    }

    #[test]
    fn test_mode_only_shows_a_notice() {
        let now = Instant::now();
        let inputs = LockInputs {
            test_mode: true,
            ..armed(now)
        };
        assert_eq!(decide(&inputs), LockDecision::Notice);
    }

    #[test]
    fn safe_remove_is_skipped_only_with_the_option_and_inside_30_seconds() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let mk = |option, ask, now| LockInputs {
            skip_safe_remove: option,
            query_remove_at: Some(at(ask)),
            now: at(now),
            ..armed(t0)
        };
        assert!(matches!(decide(&mk(true, 0, 5)), LockDecision::Skip(_)));
        assert!(matches!(decide(&mk(true, 0, 30)), LockDecision::Skip(_)));
        assert_eq!(decide(&mk(true, 0, 31)), LockDecision::Lock, "too late");
        assert_eq!(decide(&mk(false, 0, 5)), LockDecision::Lock, "option off");
    }

    #[test]
    fn a_removal_right_after_resume_or_display_on_is_skipped() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let resumed = |ago: u64| LockInputs {
            resumed_at: Some(at(100)),
            now: at(100 + ago),
            ..armed(t0)
        };
        assert!(matches!(decide(&resumed(14)), LockDecision::Skip(_)));
        assert_eq!(decide(&resumed(16)), LockDecision::Lock);
        let display = |ago: u64| LockInputs {
            display_on_at: Some(at(100)),
            now: at(100 + ago),
            ..armed(t0)
        };
        assert!(matches!(decide(&display(10)), LockDecision::Skip(_)));
        assert_eq!(decide(&display(20)), LockDecision::Lock);
    }

    #[test]
    fn a_locked_session_and_a_master_switch_off_only_skip() {
        let now = Instant::now();
        let locked = LockInputs {
            session_locked: true,
            ..armed(now)
        };
        assert!(matches!(decide(&locked), LockDecision::Skip(_)));
        let off = LockInputs {
            master: false,
            ..armed(now)
        };
        assert!(matches!(decide(&off), LockDecision::Skip(_)));
    }

    #[test]
    fn the_simulation_names_the_signal_or_the_reason() {
        let said = simulation_text(LockDecision::Lock, ArmSignal::Media);
        assert_eq!(
            said,
            "Simulation: this PC would lock (signal: card removal (media event))."
        );
        let skip = simulation_text(
            LockDecision::Skip("Windows is already locked"),
            ArmSignal::Interface,
        );
        assert!(skip.starts_with("Simulation: no lock") && skip.contains("already locked"));
    }
}
