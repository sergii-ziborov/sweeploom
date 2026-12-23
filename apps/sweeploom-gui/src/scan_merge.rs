//! Fold background results into what is already on screen.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use sweeploom_core::CandidateId;
use sweeploom_dev::ReviewRow;
use sweeploom_storage::{InventoryReport, ScanTick, is_discoverable_below, path_is_under};

use super::RebuildMsg;
use crate::app::SweepLoomApp;

/// Fold at most `row_budget` streamed rows. True when the channel still has some.
pub(super) fn take_rebuild(app: &mut SweepLoomApp, row_budget: usize) -> bool {
    let Some(rx) = app.rebuild_rx.clone() else {
        return false;
    };
    let mut used = 0usize;
    while used < row_budget {
        let Ok(message) = rx.try_recv() else {
            return false;
        };
        let outcome = match message {
            RebuildMsg::Projects(projects) => {
                // A check for one Clean click knows only its own projects.
                if !app.native_cleanup.checking() {
                    app.scan_history.remember_projects(&projects);
                    app.project_roots = projects;
                    app.action_message =
                        Some("Projects found. Sizing cleanup candidates in the background…".into());
                }
                used += 1;
                continue;
            }
            RebuildMsg::Rows(rows) => {
                used += rows.len().max(1);
                let rows = with_disk_bytes(app.inventory.as_ref(), rows);
                merge_rows(&mut app.review, rows);
                continue;
            }
            RebuildMsg::Finished(outcome) => outcome,
        };
        app.rebuild_rx = None;
        let checking = app.native_cleanup.checking();
        match outcome {
            Ok((projects, rows)) => {
                let rows = with_disk_bytes(app.inventory.as_ref(), rows);
                let n = rows.len();
                app.scan_history.record_review(&rows);
                if checking {
                    // The check saw these projects afresh: rows it did not find again are gone.
                    app.review.retain(|row| {
                        !projects
                            .iter()
                            .any(|project| row.candidate.path.starts_with(project))
                    });
                    merge_rows(&mut app.review, rows);
                } else {
                    app.project_roots = projects;
                    replace_rows(&mut app.review, rows);
                    app.action_message = Some(format!("{n} candidates"));
                }
            }
            Err(error) => {
                app.native_cleanup.take_check();
                app.action_message = Some(error);
            }
        }
        if let Some(paths) = app.native_cleanup.take_check() {
            app.finish_clean(&paths);
        }
        return false;
    }
    !rx.is_empty()
}

fn with_disk_bytes(report: Option<&InventoryReport>, mut rows: Vec<ReviewRow>) -> Vec<ReviewRow> {
    if let Some(report) = report {
        for row in &mut rows {
            row.candidate.allocated_bytes = report
                .stored_disk_bytes(&row.candidate.path)
                .or(row.candidate.allocated_bytes);
        }
    }
    rows
}

/// A streamed batch replaces rows for the same paths and keeps every other row.
pub(crate) fn merge_rows(review: &mut Vec<ReviewRow>, rows: Vec<ReviewRow>) {
    let mut fresh: HashMap<PathBuf, ReviewRow> = rows
        .into_iter()
        .map(|row| (row.candidate.path.clone(), row))
        .collect();
    for row in review.iter_mut() {
        if let Some(mut update) = fresh.remove(&row.candidate.path) {
            keep_choice(&mut update, row);
            *row = update;
        }
    }
    let mut added: Vec<ReviewRow> = fresh.into_values().collect();
    added.sort_by(|left, right| left.candidate.path.cmp(&right.candidate.path));
    review.extend(added);
    renumber(review);
}

/// The final list drops vanished rows; the user's choices survive by path.
pub(crate) fn replace_rows(review: &mut Vec<ReviewRow>, mut rows: Vec<ReviewRow>) {
    let previous: HashMap<PathBuf, &ReviewRow> = review
        .iter()
        .map(|row| (row.candidate.path.clone(), row))
        .collect();
    for row in &mut rows {
        if let Some(old) = previous.get(&row.candidate.path) {
            keep_choice(row, old);
        }
    }
    *review = rows;
    renumber(review);
}

fn keep_choice(update: &mut ReviewRow, old: &ReviewRow) {
    // A row that became blocked is never kept selected.
    if !update.candidate.safety.is_blocked() {
        update.selected = old.selected;
    }
}

fn renumber(review: &mut [ReviewRow]) {
    for (index, row) in review.iter_mut().enumerate() {
        row.candidate.id = CandidateId(index as u64 + 1);
    }
}

/// A finished walk replaces the tree on screen. It starts no review.
pub(super) fn apply_tree(app: &mut SweepLoomApp, report: InventoryReport) {
    let at = crate::scan_history::now_ms();
    app.inventory_at = Some(at);
    app.inventory_cached = false;
    app.scan_entries = report.entries;
    app.scan_bytes = report.tree.disk_bytes();
    let known: HashSet<&PathBuf> = app.project_roots.iter().collect();
    let added: Vec<PathBuf> = report
        .projects
        .iter()
        .filter(|path| !known.contains(path) && is_discoverable_below(&report.root, path))
        .cloned()
        .collect();
    app.project_roots.extend(added);
    // A verdict belongs to the tree it was made against. The new scan drops them; the next
    // Clean generated click checks the projects again.
    app.review
        .retain(|row| !path_is_under(&row.candidate.path, &report.root));
    let same_root = app
        .inventory
        .as_ref()
        .is_some_and(|item| item.root == report.root);
    if !same_root {
        app.expanded_explorer.clear();
        app.selected_explorer.clear();
        app.explorer_folder = None;
    }
    app.inventory = Some(report);
    app.action_message = Some("Folders ready.".to_owned());
}

/// Stream the root preview, unless a finished tree is on screen.
pub(super) fn apply_tick(app: &mut SweepLoomApp, tick: ScanTick) {
    app.scan_entries = tick.entries;
    app.scan_bytes = tick.allocated_bytes.unwrap_or(tick.logical_bytes);
    app.scan_hint = tick.hint;
    let Some(tree) = tick.root else {
        return;
    };
    // A scan on screen stays until the new one is done; only a first walk streams a preview.
    if app.inventory_at.is_some() && app.inventory.is_some() {
        return;
    }
    app.inventory = Some(InventoryReport {
        root: tree.path.clone(),
        tree,
        projects: Vec::new(),
        project_bytes: Vec::new(),
        project_disk_bytes: Vec::new(),
        entries: tick.entries,
        errors: 0,
        capped: false,
        project_facts: Vec::new(),
        projects_truncated: false,
        walked: Vec::new(),
        git_roots: Vec::new(),
        unread: Vec::new(),
    });
}

pub(super) fn take_apply_job(app: &mut SweepLoomApp) {
    let Some(rx) = &app.apply_rx else {
        return;
    };
    let Ok((summary, receipt)) = rx.try_recv() else {
        return;
    };
    app.apply_rx = None;
    app.last_receipt = Some(receipt);
    app.last_cleanup_summary = Some(summary.clone());
    app.action_message = Some(summary);
    // The confirmed paths are checked one by one: no walk, no review rebuild.
    let cleaned = std::mem::take(&mut app.native_cleanup.cleaned);
    forget_cleaned(app, &cleaned);
}

/// Drop what a cleanup removed from the tree and the review, keeping only paths that are gone.
fn forget_cleaned(app: &mut SweepLoomApp, cleaned: &[PathBuf]) {
    let gone: Vec<PathBuf> = cleaned
        .iter()
        .filter(|path| std::fs::symlink_metadata(path).is_err())
        .cloned()
        .collect();
    if gone.is_empty() {
        return;
    }
    if let Some(report) = &mut app.inventory {
        crate::disk_actions::remove_nodes(&mut report.tree, &gone);
    }
    app.review
        .retain(|row| !gone.iter().any(|path| row.candidate.path.starts_with(path)));
    app.selected_explorer.clear();
}

pub(super) fn take_ai(app: &mut SweepLoomApp) {
    let outcome = {
        let Some(rx) = &app.ai_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(_) => return,
        }
    };
    app.ai_rx = None;
    app.ai_listing = false;
    match outcome {
        Ok(offers) => {
            let n = offers.len();
            let values = offers
                .iter()
                .flat_map(|offer| {
                    std::iter::once(crate::scan_history::candidate_value(
                        &offer.candidate,
                        !offer.capped,
                    ))
                    .chain(offer.entries.iter().map(|entry| {
                        crate::scan_history::candidate_value(&entry.candidate, !offer.capped)
                    }))
                })
                .collect();
            app.scan_history.record_batch(
                crate::scan_history::Source::Ai,
                values,
                crate::scan_history::now_ms(),
            );
            app.ai_offers = Some(offers);
            app.action_message = Some(format!("{n} AI store(s) sized"));
        }
        Err(error) => app.action_message = Some(error),
    }
}
