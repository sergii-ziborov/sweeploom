//! Fixture alerts of Watch 2 for the shots and the demo list. Owner: package W2.
//!
//! **Stub.** The list is empty until W2 lands; the shot table is in the spec (C.3).

use std::time::SystemTime;

use super::types::Alert;

/// The Watch 2 fixtures, merged into the W fixtures by shots_watch.
pub(crate) fn alerts(now: SystemTime) -> Vec<Alert> {
    let _ = now;
    Vec::new()
}
