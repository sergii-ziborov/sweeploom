//! The action bar under the chips: Show in the file manager, Clean generated and platform-trash
//! actions for the selected rows. Every safety rule of the confirmations stays as it is.

use std::path::PathBuf;

use eframe::egui::{self, RichText};

use super::explorer_filter::Filter;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::{theme, widgets};

/// The selection, outermost folders only: a folder already covers everything inside it.
pub(crate) fn outermost(selected: &std::collections::HashSet<PathBuf>) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = selected.iter().cloned().collect();
    paths.sort();
    let mut kept: Vec<PathBuf> = Vec::new();
    for path in paths {
        if kept.last().is_none_or(|last| !path.starts_with(last)) {
            kept.push(path);
        }
    }
    kept
}

/// Why Clean generated is off, in words.
fn clean_reason(app: &SweepLoomApp, paths: &[PathBuf], busy: bool) -> Option<String> {
    if busy {
        return Some("A cleanup is already running".to_owned());
    }
    if paths.is_empty() {
        return Some("Select one or more rows first".to_owned());
    }
    if app.clean_possible(paths) {
        return None;
    }
    Some(if app.blocked_candidates_for(paths).is_empty() {
        "Nothing regenerable in the selection: pick build output or a cache".to_owned()
    } else {
        app.nothing_to_clean(paths)
    })
}

/// A Clean click over many projects asks before it starts that walk.
fn broad_check(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some((_, count)) = app.native_cleanup.broad_check() else {
        return;
    };
    let (mut yes, mut no) = (false, false);
    ui.horizontal(|ui| {
        ui.label(format!(
            "Check {count} projects before cleaning? This reads each one."
        ));
        yes = widgets::button(ui, "Check them", true).clicked();
        no = widgets::button(ui, "Cancel", true).clicked();
    });
    if yes {
        app.confirm_broad_check();
    } else if no {
        app.native_cleanup.decline_broad();
    }
}

/// A line for rows whose rule says another tool removes them.
fn own_tool_note(app: &SweepLoomApp, paths: &[PathBuf]) -> Option<String> {
    let index = app.native_cleanup.index()?;
    let mut labels: Vec<&str> = Vec::new();
    for item in index.matches.values().flatten() {
        let inspect = item.policy == Some(sweeploom_workstation::catalog::Policy::Inspect);
        if inspect && paths.iter().any(|path| item.path.starts_with(path)) {
            labels.extend(item.label.filter(|label| !labels.contains(label)));
        }
    }
    labels.sort_unstable();
    (!labels.is_empty()).then(|| {
        labels
            .iter()
            .map(|label| format!("Remove {label} with its own tool"))
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    })
}

pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let paths = outermost(&app.selected_explorer);
    let bytes: u64 = app
        .inventory
        .as_ref()
        .map(|report| {
            paths
                .iter()
                .filter_map(|path| report.node(path))
                .map(|node| node.disk_bytes())
                .sum()
        })
        .unwrap_or(0);
    let busy = app.apply_rx.is_some()
        || app.disk_actions.busy()
        || app.native_cleanup.dialog_open()
        || app.native_cleanup.checking();
    let clean_off = clean_reason(app, &paths, busy);
    let (mut reveal, mut clean, mut trash, mut delete) = (false, false, false, false);
    widgets::toolbar(ui, |ui| {
        let none = paths.is_empty();
        reveal = widgets::button(ui, &crate::platform::reveal_label(), !none)
            .on_disabled_hover_text("Select one or more rows first")
            .clicked();
        let button = widgets::danger_button(ui, "Clean generated\u{2026}", clean_off.is_none());
        clean = button
            .on_disabled_hover_text(clean_off.clone().unwrap_or_default())
            .clicked();
        let label = crate::platform::move_to_trash_label();
        let trash_off = if busy {
            Some("A cleanup is already running")
        } else if none {
            Some("Select one or more rows first")
        } else {
            None
        };
        trash = widgets::danger_button(ui, &label, trash_off.is_none())
            .on_disabled_hover_text(trash_off.unwrap_or_default())
            .clicked();
        let delete_off = if busy {
            Some("A cleanup or deletion is already running")
        } else if none {
            Some("Select one or more rows first")
        } else {
            None
        };
        delete = widgets::danger_button(ui, "Permanently delete\u{2026}", delete_off.is_none())
            .on_disabled_hover_text(delete_off.unwrap_or_default())
            .on_hover_text("Deletes for good after explicit confirmation; this cannot be undone.")
            .clicked();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if none {
                "Nothing selected".to_owned()
            } else {
                format!("{} selected \u{b7} {}", paths.len(), format_bytes(bytes))
            };
            ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
        });
    });
    if reveal {
        app.reveal_paths(&paths);
    }
    if clean {
        app.clean_selection(&paths);
    }
    if trash {
        app.request_trash(&paths);
    }
    if delete {
        app.request_delete(&paths);
    }
    crate::disk_actions::assessment_panel(app, ui, &paths);
    notes(app, ui, &paths);
}

/// What sits right under the card: a running check, the last action's result, own-tool hints.
fn notes(app: &mut SweepLoomApp, ui: &mut egui::Ui, paths: &[PathBuf]) {
    broad_check(app, ui);
    if app.native_cleanup.checking() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            widgets::caption(ui, app.action_message.clone().unwrap_or_default());
        });
    } else {
        widgets::action_note(ui, app.action_message.as_deref());
    }
    if let Some(note) = own_tool_note(app, paths) {
        widgets::caption(ui, note);
    }
    if app.native_cleanup.filter() != Filter::All && app.inventory.is_some() {
        ui.add_space(theme::XS);
    }
}
