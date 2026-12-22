//! Reclaimable bytes of the generated folders the review has checked.

use crate::app::SweepLoomApp;

/// Unique reclaimable estimate across Project output rows (nested paths count once).
///
/// Before anything was checked, the saved scan's Build output total stands in, as a lower bound.
pub(crate) fn review_bytes(app: &SweepLoomApp) -> Option<(u64, bool)> {
    if app.review.is_empty() {
        let (bytes, _) = app
            .native_cleanup
            .index()?
            .totals
            .get(&crate::native_cleanup::Filter::BuildOutput)?;
        return (*bytes > 0).then_some((*bytes, false));
    }
    let unique = sweeploom_core::reclaim_set(
        &app.review
            .iter()
            .map(|row| row.candidate.clone())
            .collect::<Vec<_>>(),
    );
    Some((
        unique.unique_estimate.bytes,
        unique.unique_estimate.complete,
    ))
}

#[path = "review_ops.rs"]
mod ops;
