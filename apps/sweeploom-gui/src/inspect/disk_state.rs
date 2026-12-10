//! What the open-files area shows: the merged listing of every member in scope,
//! or the one sentence that explains why there is none.

use eframe::egui::{self, RichText};
use sweeploom_core::ProcessKey;
use sweeploom_procio::{Access, Listing};

use super::disk_job::{DiskJob, STORE_NOTE};
use super::disk_tree::Item;
use crate::icons::{Glyph, TabGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

/// Why one member contributed no files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Issue {
    Denied(Access),
    TimedOut,
    Unsupported,
}

/// The merged listing.
#[derive(Clone, Debug, Default)]
pub(super) struct Ready {
    pub items: Vec<Item>,
    pub truncated: bool,
    pub timed_out: bool,
    pub issues: Vec<(String, Issue)>,
    /// Members read so far and total, while the job still runs.
    pub reading: Option<(usize, usize)>,
}

/// State of the open-files area.
#[derive(Clone, Debug)]
pub(super) enum Files {
    NotRunning,
    Loading { done: usize, total: usize },
    Denied(Access),
    Unsupported(&'static str),
    Ready(Ready),
}

/// Merge the cached listings of `members`. `multi` puts a process chip on every row.
pub(super) fn collect(
    job: &DiskJob,
    members: &[(ProcessKey, String)],
    multi: bool,
    running: bool,
) -> Files {
    let mut ready = Ready::default();
    let (mut answered, mut lists) = (0, 0);
    let mut refusals: Vec<Files> = Vec::new();
    for (key, label) in members {
        let Some(entry) = job.cache.get(key) else {
            continue;
        };
        answered += 1;
        match &entry.listing {
            Listing::Files {
                items,
                truncated,
                timed_out,
                ..
            } => {
                lists += 1;
                let owner = multi.then(|| label.clone());
                ready.items.extend(items.iter().map(|file| Item {
                    file: file.clone(),
                    owner: owner.clone(),
                }));
                ready.truncated |= *truncated;
                ready.timed_out |= *timed_out;
                if *timed_out {
                    ready.issues.push((label.clone(), Issue::TimedOut));
                }
            }
            Listing::Denied(access) => {
                ready.issues.push((label.clone(), Issue::Denied(*access)));
                refusals.push(Files::Denied(*access));
            }
            Listing::Unsupported(text) => {
                ready.issues.push((label.clone(), Issue::Unsupported));
                refusals.push(Files::Unsupported(text));
            }
            Listing::Gone => {}
        }
    }
    let total = members.len();
    let done = job.progress.map_or(answered, |(done, _)| done);
    let loading = Files::Loading { done, total };
    if answered == 0 {
        return if running { loading } else { Files::NotRunning };
    }
    if lists == 0 {
        if refusals.is_empty() {
            return Files::NotRunning;
        }
        let settled = answered == total || !job.in_flight();
        return if settled {
            refusals.swap_remove(0)
        } else {
            loading
        };
    }
    ready.reading = job.progress.filter(|_| job.in_flight());
    Files::Ready(ready)
}
/// Header-chip text for one refused or stalled member.
pub(super) fn issue_text(issue: &Issue) -> &'static str {
    match issue {
        Issue::Denied(_) => "denied",
        Issue::TimedOut => "timed out",
        Issue::Unsupported => "not available",
    }
}

fn os_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "The OS"
    }
}

/// Sentence for a refused listing.
pub(super) fn denied_text(access: Access) -> String {
    match access {
        Access::Protected => format!(
            "{} protects this process; its open files can't be listed.",
            os_name()
        ),
        Access::Elevated => "This process runs as administrator. Restart SweepLoom as administrator to list its files.".to_owned(),
        Access::OtherUser => "This process belongs to another user; its open files can't be listed.".to_owned(),
        Access::Other(code) => format!("The OS refused to list this process's files (code {code})."),
    }
}

/// Sentence for a listing the platform or build cannot give.
pub(super) fn unsupported_text(text: &'static str) -> &'static str {
    if text == STORE_NOTE || text.starts_with("Paused") || text.starts_with("Could not") {
        text
    } else {
        "Open files are not available on this OS yet."
    }
}

/// Draw a state that replaces the list. `Ready` draws nothing.
pub(super) fn draw_state(ui: &mut egui::Ui, files: &Files) {
    let lock = Some(Glyph::Tab(TabGlyph::Lock));
    let info = Some(Glyph::Tab(TabGlyph::Info));
    match files {
        Files::Ready(_) => {}
        Files::NotRunning => super::parts::state_card(
            ui,
            info,
            "Open files are only available for running processes.",
            false,
        ),
        Files::Loading { done, total } => {
            let text = if *total > 1 {
                format!("Reading {done} of {total}…")
            } else {
                "Reading open handles…".to_owned()
            };
            super::parts::state_card(ui, None, &text, true);
        }
        Files::Denied(access) => {
            let glyph = if matches!(access, Access::Other(_)) {
                info
            } else {
                lock
            };
            super::parts::state_card(ui, glyph, &denied_text(*access), false);
        }
        Files::Unsupported(text) => {
            let glyph = if text.starts_with("Paused") {
                Some(Glyph::Tab(TabGlyph::Pause))
            } else {
                info
            };
            super::parts::state_card(ui, glyph, unsupported_text(text), false);
        }
    }
}

/// Caption lines under the list header: stalls, caps and members that failed.
pub(super) fn draw_caveats(ui: &mut egui::Ui, ready: &Ready, capped: Option<(usize, usize)>) {
    if let Some((done, total)) = ready.reading {
        ui.horizontal(|ui| {
            ui.spinner();
            widgets::caption(ui, format!("Reading {done} of {total}…"));
        });
    }
    if ready.timed_out {
        ui.label(
            RichText::new("Stopped after 4 s. Some handles did not answer and were skipped.")
                .size(12.5)
                .color(theme::tone(ui, Tone::Caution)),
        );
    }
    if ready.truncated {
        widgets::caption(
            ui,
            format!(
                "Showing the first {} open files; more are open.",
                group_digits(ready.items.len())
            ),
        );
    }
    if let Some((shown, total)) = capped {
        widgets::caption(ui, format!("First {shown} of {total} processes."));
    }
    if !ready.issues.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (label, issue) in &ready.issues {
                let tone = if *issue == Issue::TimedOut {
                    Tone::Caution
                } else {
                    Tone::Muted
                };
                widgets::pill(ui, &format!("{label}: {}", issue_text(issue)), tone);
            }
        });
    }
}

/// 2000 -> "2,000".
pub(super) fn group_digits(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
