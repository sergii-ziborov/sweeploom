//! Alerts as the rewind timeline records them.

use std::time::SystemTime;

use super::{Severity, Watch};

/// An alert that fired, reduced to what the timeline keeps.
pub(crate) struct Fired {
    /// Stable alert id.
    pub id: u64,
    /// Severity.
    pub severity: Severity,
    /// Title.
    pub title: String,
    /// First observation.
    pub first_seen: SystemTime,
}

impl Watch {
    /// Alerts whose first observation is after `since`.
    pub(crate) fn fired_since(&self, since: SystemTime) -> Vec<Fired> {
        self.book
            .alerts
            .iter()
            .filter(|alert| alert.first_seen > since)
            .map(|alert| Fired {
                id: alert.id.0,
                severity: alert.severity,
                title: alert.title.clone(),
                first_seen: alert.first_seen,
            })
            .collect()
    }
}
