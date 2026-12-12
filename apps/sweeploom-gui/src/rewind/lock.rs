//! Locking or sleeping the machine clears the timeline, in both tray modes.
//!
//! The OS signal comes from the device hub. It is not on this base, so
//! nothing calls `on_power` yet; the UI-stall rule (`clock::Heartbeat`) still
//! catches sleep on every OS.

use sweeploom_rewind::ClearReason;

use super::clear;
use crate::app::SweepLoomApp;

/// What the OS told us.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Power {
    /// The session was locked.
    Locked,
    /// The machine is going to sleep.
    Suspend,
}

/// Clear everything recorded so far.
#[allow(dead_code)]
pub(crate) fn on_power(app: &mut SweepLoomApp, event: Power) {
    let reason = match event {
        Power::Locked => ClearReason::OsLock,
        Power::Suspend => ClearReason::Sleep,
    };
    clear(app, reason);
}
