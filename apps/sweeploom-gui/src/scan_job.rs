//! Folder scans and Review rebuilds run off the UI thread.
//! The window folds only a slice of each result, so navigation stays live.

#[path = "scan_merge.rs"]
mod merge;
#[path = "scan_run.rs"]
mod run;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::{Receiver, unbounded};
use sweeploom_core::{Candidate, ExecutionContext, ProcessSnapshot, Receipt};
use sweeploom_dev::ReviewRow;
use sweeploom_exec::{apply_plan_with, build_plan_with};
use sweeploom_platform::UserLocations;
use sweeploom_storage::{InventoryLimits, InventoryReport, ScanTick, scan_inventory_cancellable};

use crate::review_extra;

/// Result of a Review-only rebuild. Inventory is left untouched.
pub type RebuildOutcome = Result<(Vec<PathBuf>, Vec<ReviewRow>), String>;

/// Project discovery is available while cleanup candidates are still being sized.
#[derive(Debug)]
pub enum RebuildMsg {
    /// Discovered roots, before artifact and AI-store measurements.
    Projects(Vec<PathBuf>),
    /// One project's (or the extra stores') rows, as soon as they are sized.
    Rows(Vec<ReviewRow>),
    /// Final cleanup listing or error.
    Finished(RebuildOutcome),
}

/// Progress or finished Explorer walk.
pub enum ScanMsg {
    /// Counters (and maybe a shallow folder preview) from the walker.
    Progress(ScanTick),
    /// Full inspector tree. Review rows follow later.
    Tree(InventoryReport),
    /// The folder walk finished, independently of the Review rebuild.
    Finished(Result<(), String>),
    /// History samples already walked on the scan thread.
    History(crate::scan_history::ExplorerFold),
    /// Project facts of the walk, for the project registry. Never archived.
    Facts(Box<sweeploom_storage::ProjectScan>),
}

/// The scan message that ends a walk the user stopped.
pub(crate) const STOPPED: &str = "Scan stopped";

/// Start a home/folder walk. The UI polls [`Receiver::try_recv`]. Raising `stop` ends the walk
/// early: nothing but the final `Finished(Err(STOPPED))` is sent then.
#[must_use]
pub fn spawn(root: PathBuf, stop: Arc<AtomicBool>) -> Receiver<ScanMsg> {
    let (tx, rx) = unbounded();
    thread::spawn(move || {
        let tick_tx = tx.clone();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut report =
                scan_inventory_cancellable(&root, InventoryLimits::gui(), &stop, |mut tick| {
                    // Drop the preview tree on this thread. The UI only needs counters.
                    tick.root = None;
                    let _ = tick_tx.send(ScanMsg::Progress(tick));
                })
                .map_err(|error| error.to_string())?;
            if stop.load(Ordering::Relaxed) {
                return Err(STOPPED.to_owned());
            }
            // The facts go to the registry on their own message, not into the archived scan.
            let facts = report.take_project_scan();
            let fold =
                crate::scan_history::prepare_explorer(&report, crate::scan_history::now_ms());
            let _ = tick_tx.send(ScanMsg::Tree(report));
            let _ = tick_tx.send(ScanMsg::Facts(Box::new(facts)));
            let _ = tick_tx.send(ScanMsg::History(fold));
            Ok(())
        }))
        .unwrap_or_else(|_| Err("scan panicked".to_owned()));
        let _ = tx.send(ScanMsg::Finished(outcome));
    });
    rx
}

/// Inspect AI stores off the UI thread.
#[must_use]
pub fn spawn_ai(locations: UserLocations) -> Receiver<Result<Vec<sweeploom_ai::AiOffer>, String>> {
    let (tx, rx) = unbounded();
    thread::spawn(move || {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut offers = sweeploom_ai::inspect_offers(&locations);
            offers.retain(|offer| crate::folder_access::allowed(&offer.candidate.path));
            offers
        }))
        .map_err(|_| "AI listing panicked".to_owned());
        let _ = tx.send(outcome);
    });
    rx
}

/// Size generated trees without blocking the window. With `discover`, projects are found first
/// and temp / Downloads / AI stores are sized alongside; without it only `inventory_projects`
/// are checked, nothing is discovered.
#[must_use]
pub fn spawn_review(
    discover: bool,
    inventory_root: Option<PathBuf>,
    inventory_projects: Vec<PathBuf>,
    current_project: Option<PathBuf>,
    processes: Vec<ProcessSnapshot>,
    locations: UserLocations,
) -> Receiver<RebuildMsg> {
    let (tx, rx) = unbounded();
    thread::spawn(move || {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let projects = if discover {
                review_extra::project_roots(
                    inventory_root.as_deref(),
                    &locations,
                    &inventory_projects,
                    current_project.as_deref(),
                )
            } else {
                inventory_projects.clone()
            };
            let _ = tx.send(RebuildMsg::Projects(projects.clone()));
            let (mut rows, extra) = thread::scope(|scope| {
                let extra = scope.spawn(|| {
                    if !discover {
                        return Vec::new();
                    }
                    let rows = review_extra::extra_rows(&locations);
                    let _ = tx.send(RebuildMsg::Rows(rows.clone()));
                    rows
                });
                let rows = sweeploom_dev::collect_review_with(&projects, &processes, |rows| {
                    let _ = tx.send(RebuildMsg::Rows(rows.to_vec()));
                });
                (rows, extra.join().unwrap_or_default())
            });
            rows.extend(extra);
            (projects, rows)
        }))
        .map_err(|_| "rebuild review panicked".to_owned());
        let _ = tx.send(RebuildMsg::Finished(outcome));
    });
    rx
}

/// Apply a cleanup plan off the UI thread.
#[must_use]
pub fn spawn_apply(
    candidates: Vec<Candidate>,
    processes: Vec<ProcessSnapshot>,
) -> Receiver<(String, Receipt)> {
    let (tx, rx) = unbounded();
    thread::spawn(move || {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let ctx = ExecutionContext::observed(&processes);
            let plan = build_plan_with(&candidates, None, &ctx);
            let (report, receipt) = apply_plan_with(&plan, &ctx);
            let details = report
                .skipped
                .iter()
                .map(|(id, reason)| format!("candidate {}: {reason:?}", id.0))
                .chain(
                    report
                        .failures
                        .iter()
                        .map(|(id, reason)| format!("candidate {}: {reason}", id.0)),
                )
                .collect::<Vec<_>>()
                .join("; ");
            let summary = format!(
                "deleted={} skipped={} failed={} planned={} {}",
                report.counts.deleted,
                report.skipped.len(),
                report.counts.failed,
                crate::format::format_bytes(receipt.estimated_physical_bytes),
                details
            );
            (summary, receipt)
        }))
        .unwrap_or_else(|_| {
            (
                "apply panicked".to_owned(),
                Receipt {
                    plan: sweeploom_core::PlanId(0),
                    started: std::time::SystemTime::now(),
                    finished: std::time::SystemTime::now(),
                    selected_logical_bytes: 0,
                    estimated_physical_bytes: 0,
                    actual_free_space_delta: None,
                    counts: sweeploom_core::ReceiptCounts::default(),
                },
            )
        });
        let _ = tx.send(outcome);
    });
    rx
}

#[cfg(test)]
#[path = "scan_job_tests.rs"]
mod tests;
