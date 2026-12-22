//! The toolbar beside a file selection: what Clean would do, and why it cannot.
//!
//! The note never says a bare "0 cleanable": when something is blocked it names
//! the first blocker, and when something is cleanable under a caution it says so.

use std::path::{Path, PathBuf};

use eframe::egui;
use sweeploom_core::{Candidate, DeletionStrategy, UserPolicy};

use super::can_clean;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::widgets;

/// What a selection offers to clean, and what stops the rest.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Summary {
    /// Items Clean would delete.
    pub cleanable: usize,
    /// Bytes those items hold.
    pub bytes: u64,
    /// Distinct cautions on the cleanable items, such as `uncommitted changes in project`.
    pub warnings: Vec<String>,
    /// Items that cannot be cleaned.
    pub blocked: usize,
    /// The first blocker in words, and how many blocked items share it.
    pub first: Option<(String, usize)>,
}

/// Summarize `cleanable` and `blocked`, both already reduced to outermost folders.
pub(super) fn summarize(cleanable: &[Candidate], blocked: &[Candidate]) -> Summary {
    let mut warnings: Vec<String> = Vec::new();
    for text in cleanable.iter().flat_map(Candidate::warning_reasons) {
        if !warnings.contains(&text) {
            warnings.push(text);
        }
    }
    let reasons: Vec<String> = blocked.iter().filter_map(blocked_reason).collect();
    let first = reasons.first().map(|reason| {
        let same = reasons.iter().filter(|other| *other == reason).count();
        (reason.clone(), same)
    });
    Summary {
        cleanable: cleanable.len(),
        bytes: cleanable
            .iter()
            .map(|item| item.allocated_bytes.unwrap_or(item.logical_bytes))
            .sum(),
        warnings,
        blocked: blocked.len(),
        first,
    }
}

impl Summary {
    /// The line after the buttons. `selected` is how many rows are ticked.
    pub(super) fn note(&self, selected: usize) -> String {
        let blocker = self.first.as_ref().map(|(reason, count)| {
            if *count > 1 {
                format!("{reason} ({count} items)")
            } else {
                reason.clone()
            }
        });
        if self.cleanable == 0 {
            return match blocker {
                Some(text) => format!("{selected} selected · blocked: {text}"),
                None => format!("{selected} selected · nothing to clean"),
            };
        }
        let mut line = format!(
            "{selected} selected · {} cleanable",
            format_bytes(self.bytes)
        );
        if !self.warnings.is_empty() {
            line.push_str(&format!(" ({})", self.warnings.join(", ")));
        }
        if let Some(text) = blocker {
            line.push_str(&format!(" · {} blocked: {text}", self.blocked));
        }
        line
    }

    /// Hover text for a disabled Clean button. `fallback` applies when nothing is blocked.
    pub(super) fn hint(&self, fallback: &str) -> String {
        match &self.first {
            Some((reason, count)) if self.cleanable == 0 => {
                let items = if *count > 1 {
                    format!(" ({count} items)")
                } else {
                    String::new()
                };
                format!(
                    "Blocked: {reason}{items}. Clear that, then try again. Blockers are also shown in Safety."
                )
            }
            _ => fallback.to_owned(),
        }
    }
}

/// Why a generated folder cannot be cleaned: a blocker, or the user's own policy.
fn blocked_reason(candidate: &Candidate) -> Option<String> {
    candidate
        .block_reason()
        .or_else(|| match candidate.user_policy {
            UserPolicy::Keep => Some("you chose to keep it".to_owned()),
            UserPolicy::NeverClean => Some("it is marked never clean".to_owned()),
            UserPolicy::PinProject => Some("its project is pinned".to_owned()),
            _ => None,
        })
}

/// Generated output that safety or policy, not its kind, keeps from being cleaned.
fn held_back(candidate: &Candidate) -> bool {
    candidate.deletion == DeletionStrategy::PermanentGenerated && !can_clean(candidate)
}

/// Outermost items only: a folder already covers everything inside it.
pub(super) fn top_level(mut items: Vec<Candidate>) -> Vec<Candidate> {
    items.sort_by(|left, right| {
        let depth = |item: &Candidate| item.path.components().count();
        depth(left)
            .cmp(&depth(right))
            .then_with(|| left.path.cmp(&right.path))
    });
    let mut kept: Vec<Candidate> = Vec::new();
    for item in items {
        if !kept
            .iter()
            .any(|parent| item.path.starts_with(&parent.path))
        {
            kept.push(item);
        }
    }
    kept
}

/// The blocked part of `candidates` under any of `paths`.
pub(super) fn blocked_under<'a>(
    candidates: impl Iterator<Item = &'a Candidate>,
    paths: &[PathBuf],
) -> Vec<Candidate> {
    top_level(
        candidates
            .filter(|item| held_back(item) && under(&item.path, paths))
            .cloned()
            .collect(),
    )
}

pub(super) fn under(path: &Path, paths: &[PathBuf]) -> bool {
    paths.iter().any(|root| path.starts_with(root))
}

pub(crate) fn toolbar(app: &mut SweepLoomApp, ui: &mut egui::Ui, paths: &[PathBuf], trash: bool) {
    let ready = !paths.is_empty() && !app.disk_actions.busy() && app.apply_rx.is_none();
    let found = app.clean_candidates_for(paths);
    let summary = summarize(&found, &app.blocked_candidates_for(paths));
    if widgets::button(ui, &crate::platform::reveal_label(), !paths.is_empty()).clicked() {
        app.reveal_paths(paths);
    }
    let fallback = if trash {
        format!(
            "Select regenerable output. Inspect-only or blocked data can be inspected or explicitly moved to the {}.",
            crate::platform::trash_name()
        )
    } else {
        "Select a project with regenerable output, such as target or node_modules.".to_owned()
    };
    let hint = summary.hint(&fallback);
    if widgets::danger_button(ui, "Clean generated…", ready && !found.is_empty())
        .on_disabled_hover_text(&hint)
        .clicked()
    {
        app.request_clean(found);
    }
    if trash && widgets::danger_button(ui, &crate::platform::move_to_trash_label(), ready).clicked()
    {
        app.request_trash(paths);
    }
    if trash && widgets::danger_button(ui, "Permanently delete…", ready).clicked() {
        app.request_delete(paths);
    }
    ui.add_space(crate::theme::XS);
    // One piece: in a wrapping toolbar the whole note moves to the next row
    // instead of leaving its last word behind.
    ui.add(
        egui::Label::new(
            egui::RichText::new(summary.note(paths.len()))
                .size(12.5)
                .color(crate::theme::muted(ui)),
        )
        .extend(),
    );
}

impl SweepLoomApp {
    /// Generated output under `paths` that is held back, outermost folders only.
    pub(crate) fn blocked_candidates_for(&self, paths: &[PathBuf]) -> Vec<Candidate> {
        let ai = self
            .ai_offers
            .iter()
            .flatten()
            .flat_map(|offer| offer.entries.iter().map(|entry| &entry.candidate));
        blocked_under(
            self.review.iter().map(|row| &row.candidate).chain(ai),
            paths,
        )
    }

    /// The message for a Clean request that found nothing to delete.
    pub(crate) fn nothing_to_clean(&self, paths: &[PathBuf]) -> String {
        let summary = summarize(&[], &self.blocked_candidates_for(paths));
        summary.hint(&format!(
            "No cleanable generated files selected. Inspect-only data requires an explicit move to the {}; blockers are shown in Safety.",
            crate::platform::trash_name()
        ))
    }
}

#[cfg(test)]
#[path = "disk_toolbar_tests.rs"]
mod tests;
