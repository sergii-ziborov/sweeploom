//! Reclaimable bytes of the generated folders the review has checked.

use crate::app::SweepLoomApp;

/// Unique reclaimable estimate: the checked projects' generated folders (nested paths count
/// once), plus the saved scan's Build output of every project that was not checked.
///
/// The scan's part is a lower bound, so any of it makes the whole estimate incomplete. Before
/// anything was checked, the scan's Build output total stands in on its own.
pub(crate) fn review_bytes(app: &SweepLoomApp) -> Option<(u64, bool)> {
    let scanned = app.native_cleanup.index().and_then(|index| {
        index
            .matches
            .get(&crate::native_cleanup::Filter::BuildOutput)
    });
    if app.review.is_empty() {
        let bytes: u64 = scanned?.iter().map(|item| item.bytes).sum();
        return (bytes > 0).then_some((bytes, false));
    }
    let unique = sweeploom_core::reclaim_set(
        &app.review
            .iter()
            .map(|row| row.candidate.clone())
            .collect::<Vec<_>>(),
    );
    let (mut bytes, mut complete) = (
        unique.unique_estimate.bytes,
        unique.unique_estimate.complete,
    );
    let checked: std::collections::HashSet<&std::path::Path> = app
        .review
        .iter()
        .flat_map(|row| row.candidate.path.ancestors())
        .collect();
    for item in scanned.into_iter().flatten() {
        if !checked.contains(item.path.as_path()) {
            bytes = bytes.saturating_add(item.bytes);
            complete = false;
        }
    }
    Some((bytes, complete))
}

#[path = "review_ops.rs"]
mod ops;
