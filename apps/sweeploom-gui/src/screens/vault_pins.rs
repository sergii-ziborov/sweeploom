//! The Pins tab: encrypted repository snapshots that move by fast-forward only. "Sync when the vault
//! folder appears" no longer polls: it waits for the device hub's `VolumeArrived` signal (`tick`).

use std::path::PathBuf;

use eframe::egui::{self, Align, Layout, TextEdit};
use egui_extras::Column;

use super::jobs::Job;
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::fit::{self, TABLE_HEAD};
use crate::widgets::{self, TABLE_ROW};

/// The saved pins and the add form.
#[derive(Default)]
pub(crate) struct Pins {
    pub(super) rows: Vec<String>,
    /// Sync the pins once the next load finds the vault (a volume arrived).
    pub(super) attach: bool,
    name: String,
    repo: String,
    paths: String,
}

/// Split a pin-path field on whitespace.
#[must_use]
pub(crate) fn split_paths(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// `name  repo  paths` into three columns.
fn columns(row: &str) -> [&str; 3] {
    let mut parts = row.splitn(3, "  ");
    [
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
    ]
}

/// Height of the form under the table: two lines, the check and the gaps.
const FORM_H: f32 = 116.0;

/// The Pins tab.
pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let unlocked = app.vault.unlocked;
    widgets::row(ui, 28.0, |ui| {
        widgets::caption(
            ui,
            "Pinned files are stored encrypted and only fast-forward.",
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let sync = widgets::button(ui, "Sync now", unlocked && !app.vault.busy())
                .on_disabled_hover_text("Unlock the vault to sync.");
            if sync.clicked() {
                app.vault.run(ui.ctx(), Job::SyncPins);
            }
        });
    });
    if !app.vault.note.is_empty() {
        widgets::caption(ui, app.vault.note.clone());
    }
    ui.add_space(theme::SM);
    fit::trailing(ui, FORM_H + theme::SM, |ui, _| {
        let height = ui.available_height();
        table(app, ui, height);
    });
    ui.add_space(theme::SM);
    form(app, ui);
}

fn table(app: &SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let rows = &app.vault.pins.rows;
    if rows.is_empty() {
        widgets::caption(ui, "No pins yet.");
        return;
    }
    let body = (height - TABLE_HEAD).max(60.0);
    widgets::table(ui, "vault-pins")
        .striped(true)
        .min_scrolled_height(body)
        .max_scroll_height(body)
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::exact(110.0).clip(true))
        .column(Column::remainder().at_least(120.0).clip(true))
        .column(Column::exact(140.0).clip(true))
        .header(24.0, |mut header| {
            for title in ["Name", "Repository", "Paths"] {
                header.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(TABLE_ROW, rows.len(), |mut row| {
                let cells = columns(&rows[row.index()]);
                for text in cells {
                    row.col(|ui| {
                        ui.add(egui::Label::new(text).truncate());
                    });
                }
            });
        });
}

fn form(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let busy = app.vault.busy();
    let pins = &mut app.vault.pins;
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut pins.name)
                .desired_width(100.0)
                .hint_text("Name"),
        );
        ui.add(
            TextEdit::singleline(&mut pins.repo)
                .desired_width(ui.available_width())
                .hint_text("Repo path"),
        );
    });
    let mut pin = false;
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut pins.paths)
                .desired_width(ui.available_width() - 70.0)
                .hint_text("Relative paths, or ."),
        );
        pin = widgets::button(ui, "Pin", !busy).clicked();
    });
    if pin {
        let name = pins.name.trim().to_owned();
        let paths = split_paths(&pins.paths);
        if name.is_empty() || pins.repo.trim().is_empty() || paths.is_empty() {
            app.vault.note = "Pin needs a name, a repo, and a relative path.".to_owned();
        } else {
            let repo = PathBuf::from(pins.repo.trim());
            app.vault.run(ui.ctx(), Job::Pin { name, repo, paths });
        }
    }
    let mut watch = app.vault.watch;
    ui.horizontal(|ui| {
        if widgets::check(ui, &mut watch).changed() {
            app.vault.watch = watch;
        }
        ui.label("Sync when the vault folder appears");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_split_on_whitespace() {
        assert_eq!(split_paths(" notes/a.txt\n.\t"), vec!["notes/a.txt", "."]);
        assert!(split_paths("  ").is_empty());
    }

    #[test]
    fn a_pin_row_splits_into_name_repo_and_paths() {
        assert_eq!(
            columns("work  C:\\repo  a.txt b.txt"),
            ["work", "C:\\repo", "a.txt b.txt"]
        );
        assert_eq!(columns("only"), ["only", "", ""]);
    }
}
