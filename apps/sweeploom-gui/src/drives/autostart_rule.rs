//! When a queued run may start. Pure: no clock, no OS, no egui.

use std::time::{Duration, Instant};

/// A re-insert this soon after a finished run does not start another one.
pub(crate) const REINSERT_WINDOW: Duration = Duration::from_secs(60);
/// After SweepLoom starts, drives that are already connected wait this long (start-up is not slowed).
pub(crate) const START_GRACE: Duration = Duration::from_secs(30);

/// Everything `may_start` looks at.
pub(crate) struct StartInputs {
    /// The user pressed Sync now (not an arrival).
    pub manual: bool,
    /// `prefs.drives_auto`.
    pub master: bool,
    /// The drive's own `auto_start`.
    pub drive_auto: bool,
    pub has_jobs: bool,
    /// The drive matched its configured identity (B.2).
    pub identified: bool,
    /// BitLocker-locked: nothing can be read yet.
    pub volume_locked: bool,
    /// Windows is locked (`SessionLocked` seen, no `SessionUnlocked` since).
    pub session_locked: bool,
    /// An auto run already started for this arrival.
    pub ran_this_arrival: bool,
    /// Re-inserted within 60 s of a run that finished `Done`.
    pub reinsert_after_done: bool,
    /// Another run is going (one run at a time).
    pub other_running: bool,
    /// A pin sync or another writer is busy on this volume.
    pub volume_busy: bool,
    pub now: Instant,
    /// Not before this moment (the start-up grace).
    pub not_before: Option<Instant>,
}

/// What to do with one queued run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StartDecision {
    /// Start it now.
    Start,
    /// Keep it queued; ask again later.
    Wait(&'static str),
    /// Drop it.
    Never(&'static str),
}

/// May this run start now? A manual run ignores the arrival rules and the locked screen; an
/// auto run never starts while Windows is locked (a cloned stick plugged into a locked PC must
/// not receive the user's folders), and starts after the unlock.
pub(crate) fn may_start(i: &StartInputs) -> StartDecision {
    if !i.identified {
        return StartDecision::Never("the drive is not identified");
    }
    if !i.manual {
        if !i.master || !i.drive_auto {
            return StartDecision::Never("auto-start is off");
        }
        if !i.has_jobs {
            return StartDecision::Never("the drive has no jobs");
        }
        if i.ran_this_arrival {
            return StartDecision::Never("already ran for this arrival");
        }
        if i.reinsert_after_done {
            return StartDecision::Never("re-inserted after a finished run");
        }
    }
    if i.volume_locked {
        return StartDecision::Wait("the drive is locked");
    }
    if !i.manual && i.session_locked {
        return StartDecision::Wait("Windows is locked");
    }
    if !i.manual && i.not_before.is_some_and(|at| i.now < at) {
        return StartDecision::Wait("SweepLoom just started");
    }
    if i.other_running {
        return StartDecision::Wait("another run is going");
    }
    if i.volume_busy {
        return StartDecision::Wait("the drive is busy");
    }
    StartDecision::Start
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto(now: Instant) -> StartInputs {
        StartInputs {
            manual: false,
            master: true,
            drive_auto: true,
            has_jobs: true,
            identified: true,
            volume_locked: false,
            session_locked: false,
            ran_this_arrival: false,
            reinsert_after_done: false,
            other_running: false,
            volume_busy: false,
            now,
            not_before: None,
        }
    }

    #[test]
    fn an_auto_run_waits_while_windows_is_locked_and_starts_after_the_unlock() {
        let now = Instant::now();
        let locked = StartInputs {
            session_locked: true,
            ..auto(now)
        };
        assert!(matches!(may_start(&locked), StartDecision::Wait(_)));
        assert_eq!(may_start(&auto(now)), StartDecision::Start);
    }

    #[test]
    fn a_manual_run_does_not_wait_for_the_unlock_but_never_runs_on_an_unknown_drive() {
        let now = Instant::now();
        let manual = StartInputs {
            manual: true,
            session_locked: true,
            ran_this_arrival: true,
            ..auto(now)
        };
        assert_eq!(may_start(&manual), StartDecision::Start);
        let unknown = StartInputs {
            identified: false,
            ..manual
        };
        assert!(matches!(may_start(&unknown), StartDecision::Never(_)));
    }

    #[test]
    fn the_switches_and_the_once_per_arrival_rules() {
        let now = Instant::now();
        let never = |i: StartInputs| matches!(may_start(&i), StartDecision::Never(_));
        assert!(never(StartInputs {
            master: false,
            ..auto(now)
        }));
        assert!(never(StartInputs {
            drive_auto: false,
            ..auto(now)
        }));
        assert!(never(StartInputs {
            has_jobs: false,
            ..auto(now)
        }));
        assert!(never(StartInputs {
            ran_this_arrival: true,
            ..auto(now)
        }));
        assert!(never(StartInputs {
            reinsert_after_done: true,
            ..auto(now)
        }));
    }

    #[test]
    fn one_run_at_a_time_a_busy_volume_a_locked_drive_and_the_start_grace_all_wait() {
        let now = Instant::now();
        let wait = |i: StartInputs| matches!(may_start(&i), StartDecision::Wait(_));
        assert!(wait(StartInputs {
            other_running: true,
            ..auto(now)
        }));
        assert!(wait(StartInputs {
            volume_busy: true,
            ..auto(now)
        }));
        assert!(wait(StartInputs {
            volume_locked: true,
            ..auto(now)
        }));
        let grace = StartInputs {
            not_before: Some(now + START_GRACE),
            ..auto(now)
        };
        assert!(wait(grace));
        let after = StartInputs {
            not_before: Some(now),
            now: now + START_GRACE,
            ..auto(now)
        };
        assert_eq!(may_start(&after), StartDecision::Start);
    }
}
