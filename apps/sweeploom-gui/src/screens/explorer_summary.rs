//! The one line under the toolbar, the quiet note about unreadable folders, and the empty state.

use eframe::egui::{self, RichText};

use super::explorer_filter::Filter;
use crate::app::SweepLoomApp;
use crate::format::{format_bytes, thousands};
use crate::{theme, widgets};

/// A saved scan older than this gets a Rescan link even when it was just run.
const STALE_MS: u64 = 24 * 60 * 60 * 1000;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `20 Dec 07:56` for a unix millisecond stamp, in UTC.
pub(super) fn when(ms: u64) -> String {
    // `timestamp` is `2026-12-20 07:56:12 UTC`.
    let text = crate::scan_history::timestamp(ms);
    let (date, time) = text.split_once(' ').unwrap_or((&text, ""));
    let mut parts = date.split('-');
    let _year = parts.next();
    let month = parts
        .next()
        .and_then(|m| m.parse::<usize>().ok())
        .unwrap_or(1);
    let day = parts
        .next()
        .and_then(|d| d.parse::<u32>().ok())
        .unwrap_or(1);
    let clock = time.get(..5).unwrap_or("");
    format!("{day} {} {clock}", MONTHS[month.clamp(1, 12) - 1])
}

/// The summary line. While a walk runs it is the walk's progress instead.
pub(super) fn line(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let muted = theme::muted(ui);
    if app.scan_rx.is_some() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            let text = format!(
                "Scanning {}",
                crate::format::scan_progress(
                    &app.scan_root,
                    app.scan_entries,
                    app.scan_bytes,
                    &app.scan_hint
                )
            );
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(muted)).truncate());
        });
    } else if let Some(report) = &app.inventory {
        let mut rescan = false;
        let now = crate::scan_history::now_ms();
        ui.horizontal_wrapped(|ui| {
            let mut text = format!(
                "{} \u{b7} {} on disk \u{b7} {} items \u{b7} {} projects",
                crate::format::short_path(&report.root),
                format_bytes(report.tree.disk_bytes()),
                thousands(report.entries),
                thousands(report.projects.len() as u64)
            );
            let stale = app
                .inventory_at
                .is_some_and(|at| now.saturating_sub(at) > STALE_MS);
            if let Some(at) = app.inventory_at {
                let kind = if app.inventory_cached {
                    "Saved scan"
                } else {
                    "Scanned"
                };
                text.push_str(&format!(
                    " \u{b7} {kind} {} ({})",
                    when(at),
                    crate::format::ago(now, at)
                ));
            }
            ui.label(RichText::new(text).size(12.5).color(muted));
            if app.inventory_cached || stale {
                ui.label(RichText::new("\u{b7}").size(12.5).color(muted));
                rescan = ui.link(RichText::new("Rescan").size(12.5)).clicked();
            }
        });
        if rescan {
            app.scan_root = report_root(app);
            app.run_scan();
        }
    }
    if let Some(error) = &app.inventory_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
}

fn report_root(app: &SweepLoomApp) -> String {
    app.inventory.as_ref().map_or_else(
        || app.scan_root.clone(),
        |report| crate::format::short_path(&report.root),
    )
}

/// What the quiet unread line says, from a scan's unread folders and error count.
///
/// A folder the walk could not list is in `unread` (the outermost 200 are kept). `errors` also
/// counts files and entries that failed, so only what it has beyond the list is "other".
/// Returns the folder count, whether the list was cut off at its cap, and the other errors.
pub(super) fn unread_counts(unread: usize, errors: u64) -> (u64, bool, u64) {
    let capped = unread >= sweeploom_storage::MAX_UNREAD_LISTED;
    (unread as u64, capped, errors.saturating_sub(unread as u64))
}

/// The line itself: `142 folders could not be read`, or `200+ ... ` and `· 40 other items`.
pub(super) fn unread_text(unread: usize, errors: u64) -> Option<String> {
    let (folders, capped, other) = unread_counts(unread, errors);
    let mut parts = Vec::new();
    if folders > 0 {
        let noun = if folders == 1 { "folder" } else { "folders" };
        let plus = if capped { "+" } else { "" };
        parts.push(format!(
            "{}{plus} {noun} could not be read",
            thousands(folders)
        ));
    }
    if other > 0 {
        let noun = if other == 1 { "item" } else { "items" };
        parts.push(if folders > 0 {
            format!("{} other {noun} failed", thousands(other))
        } else {
            // A scan saved before folders were listed knows only a count.
            format!("{} {noun} could not be read", thousands(other))
        });
    }
    (!parts.is_empty()).then(|| {
        format!(
            "{} \u{b7} sizes above them are lower bounds",
            parts.join(" \u{b7} ")
        )
    })
}

/// The tallest the opened list of unread folders gets before it scrolls.
const LIST_HEIGHT: f32 = 160.0;

/// `\u{25b8} 142 folders could not be read`, opening to the list.
pub(super) fn unread(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let Some(report) = &app.inventory else {
        return;
    };
    let Some(line) = unread_text(report.unread.len(), report.errors) else {
        return;
    };
    let id = egui::Id::new("explorer-unread-open");
    let listed = !report.unread.is_empty();
    let mut open = listed && ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
    let muted = theme::muted(ui);
    ui.horizontal(|ui| {
        if listed && widgets::disclose(ui, open, muted) {
            open = !open;
        }
        ui.label(RichText::new(line).size(12.5).color(muted));
    });
    ui.data_mut(|data| data.insert_temp(id, open));
    if open {
        let text: Vec<String> = report
            .unread
            .iter()
            .map(|path| crate::format::short_path(path))
            .collect();
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(20, 2))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("explorer-unread-list")
                    .max_height(LIST_HEIGHT)
                    .show(ui, |ui| {
                        for path in &text {
                            ui.label(RichText::new(path).size(12.0).color(muted));
                        }
                    });
                if widgets::button(ui, "Copy list", true).clicked() {
                    ui.ctx().copy_text(text.join("\n"));
                }
                if text.len() >= sweeploom_storage::MAX_UNREAD_LISTED {
                    widgets::caption(
                        ui,
                        format!(
                            "Only the first {} folders are listed.",
                            sweeploom_storage::MAX_UNREAD_LISTED
                        ),
                    );
                }
                widgets::caption(
                    ui,
                    "Usually system folders and other users' profiles this account cannot open.",
                );
            });
    }
    ui.add_space(theme::XS);
}

/// The empty state: no scan has been run or restored yet.
pub(super) fn no_scan(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mut scan = false;
    let mut chosen = None;
    widgets::card(ui, |ui| {
        ui.label(RichText::new("No scan yet").strong());
        widgets::caption(
            ui,
            "Pick a drive or folder and press Scan. SweepLoom walks it once and saves the result. Nothing scans in the background.",
        );
        ui.add_space(theme::SM);
        chosen = super::disk_map::pick(ui, &app.volumes, &app.scan_root);
        ui.add_space(theme::SM);
        let root = crate::format::plain_text(app.scan_root.trim());
        let label = if root.is_empty() {
            "Scan".to_owned()
        } else {
            format!("Scan {root}")
        };
        scan = widgets::primary_button(ui, &label).clicked();
    });
    if let Some(path) = chosen {
        app.scan_root = path;
    }
    if scan {
        app.run_scan();
    }
}

/// Why a filter shows nothing: what it looks for, and what this scan found.
pub(super) fn no_matches(app: &SweepLoomApp, ui: &mut egui::Ui, filter: Filter) {
    let (root, projects) = app.inventory.as_ref().map_or((String::new(), 0), |report| {
        (
            crate::format::short_path(&report.root),
            report.projects.len(),
        )
    });
    let text = match filter {
        Filter::All => format!("{root} is empty in this scan."),
        Filter::BuildOutput if projects == 0 => format!(
            "No build output in this scan. Build output is target, node_modules, dist\u{2026} inside a project, and this scan found no projects under {root}."
        ),
        Filter::BuildOutput => format!(
            "No build output in this scan. Build output is target, node_modules, dist\u{2026} inside a project; this scan found {} projects under {root} and none had any.",
            thousands(projects as u64)
        ),
        Filter::Projects => format!(
            "No projects in this scan. A project is a folder with a Cargo.toml, package.json, .git or a similar marker; none were found under {root}."
        ),
        Filter::Packages => format!(
            "No package caches in this scan. They are the npm, pip, Cargo, Gradle\u{2026} download folders in your home folder; none were found under {root}."
        ),
        Filter::Caches => format!(
            "No caches in this scan. Caches are cache folders outside projects that no package rule claims; none were found under {root}."
        ),
        Filter::AiModels => format!(
            "No AI model folders in this scan. They are the Hugging Face, LM Studio, Whisper\u{2026} model stores in your home folder; none were found under {root}."
        ),
        Filter::Archives => format!(
            "No archives in this scan. Archives are Downloads, the Trash, backups and zip, iso or disk image files outside projects; none were found under {root}."
        ),
        Filter::Tool(_) => format!(
            "This scan shows no disk folders of {}. Its objects are listed below.",
            filter.label()
        ),
    };
    widgets::card(ui, |ui| {
        ui.label(RichText::new(text).color(theme::muted(ui)));
    });
}

#[cfg(test)]
#[path = "explorer_summary_tests.rs"]
mod tests;
