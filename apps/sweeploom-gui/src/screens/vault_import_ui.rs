//! The import dialogs: the path box, the preview with its table, and the dropped file.

use std::path::PathBuf;

use eframe::egui::{self, RichText, TextEdit, vec2};
use sweeploom_vault::RowStatus;

use super::{Parsed, host_of, is_csv, totals};
use crate::app::SweepLoomApp;
use crate::screens::vault::jobs::Job;
use crate::theme::{self, Tone};
use crate::widgets;

/// Draw the dialogs and take dropped files.
pub(in crate::screens::vault) fn draw(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let dropped = ctx.input(|input| {
        input
            .raw
            .dropped_files
            .iter()
            .find_map(|file| file.path.clone().filter(|path| is_csv(path)))
    });
    if let Some(path) = dropped {
        read(app, ctx, path);
    }
    if app.vault.import.parsed.is_some() {
        preview(app, ctx);
    } else if app.vault.import.asking {
        ask(app, ctx);
    }
}

fn read(app: &mut SweepLoomApp, ctx: &egui::Context, path: PathBuf) {
    app.vault.import.parsing = true;
    app.vault.import.error = None;
    app.vault.import.file = Some(path.clone());
    app.vault.run(ctx, Job::Import { path });
}

fn ask(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let modal = egui::Modal::new(egui::Id::new("vault.import.ask")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.label(RichText::new("Import passwords from a file").size(16.0).strong());
        ui.add_space(6.0);
        widgets::caption(
            ui,
            "Drop a CSV export from Chrome, Edge, Firefox, Bitwarden or 1Password on this window, or type its path.",
        );
        let import = &mut app.vault.import;
        ui.add(TextEdit::singleline(&mut import.path).hint_text("C:\\Users\\me\\Downloads\\passwords.csv").desired_width(f32::INFINITY));
        if let Some(error) = &import.error {
            ui.colored_label(theme::tone(ui, Tone::Warn), error);
        }
        if import.parsing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Reading\u{2026}");
            });
        }
        let ready = !import.path.trim().is_empty() && !import.parsing;
        let mut start = false;
        ui.horizontal(|ui| {
            start = widgets::button(ui, "Preview", ready).clicked();
            if widgets::button(ui, "Cancel", true).clicked() {
                import.close();
            }
        });
        start
    });
    if modal.should_close() {
        app.vault.import.close();
    } else if modal.inner {
        let path = PathBuf::from(app.vault.import.path.trim());
        read(app, ctx, path);
    }
}

fn preview(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let screen = ctx.content_rect().size();
    let size = vec2(
        (screen.x - 48.0).clamp(300.0, 720.0),
        (screen.y - 80.0).clamp(240.0, 460.0),
    );
    let importable = app.vault.import.importable();
    let mut act = None;
    let modal = egui::Modal::new(egui::Id::new("vault.import.preview")).show(ctx, |ui| {
        ui.set_width(size.x);
        let Some(parsed) = app.vault.import.parsed.as_ref() else {
            return;
        };
        let tally = totals(&parsed.statuses);
        ui.label(
            RichText::new(format!("Import from {}", parsed.label))
                .size(16.0)
                .strong(),
        );
        widgets::caption(
            ui,
            format!(
                "{} rows: {} new, {} duplicates, {} with a different password, {} invalid.",
                parsed.rows.len(),
                tally.new,
                tally.duplicate,
                tally.differs,
                tally.invalid
            ),
        );
        ui.add_space(6.0);
        table(ui, parsed, size.y - 120.0);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, "Cancel", true).clicked() {
                act = Some(false);
            }
            let label = format!("Import {importable} items");
            if widgets::primary_button(ui, &label).clicked() && importable > 0 {
                act = Some(true);
            }
        });
    });
    match act {
        Some(true) => {
            let rows = app
                .vault
                .import
                .parsed
                .take()
                .map(|parsed| parsed.rows)
                .unwrap_or_default();
            app.vault.import.running = true;
            app.vault.run(ctx, Job::ImportRun { rows });
        }
        Some(false) => app.vault.import.close(),
        None if modal.should_close() => app.vault.import.close(),
        None => {}
    }
}

fn table(ui: &mut egui::Ui, parsed: &Parsed, height: f32) {
    let rows = parsed.rows.len();
    widgets::table(ui, "vault-import-rows")
        .striped(true)
        .max_scroll_height(height.max(60.0))
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(egui_extras::Column::remainder().at_least(120.0).clip(true))
        .column(egui_extras::Column::remainder().at_least(100.0).clip(true))
        .column(egui_extras::Column::exact(150.0).clip(true))
        .header(24.0, |mut header| {
            for title in ["Title", "Username / host", "Status"] {
                header.col(|ui| {
                    ui.label(RichText::new(title).strong());
                });
            }
        })
        .body(|body| {
            body.rows(widgets::TABLE_ROW, rows, |mut row| {
                let index = row.index();
                let item = &parsed.rows[index];
                row.col(|ui| {
                    ui.add(egui::Label::new(&item.title).truncate());
                });
                row.col(|ui| {
                    let host = item.url.as_deref().map(host_of).unwrap_or_default();
                    ui.add(egui::Label::new(format!("{}  {host}", item.username)).truncate());
                });
                row.col(|ui| status(ui, &parsed.statuses[index], item.line));
            });
        });
}

fn status(ui: &mut egui::Ui, status: &RowStatus, line: usize) {
    let (text, tone) = match status {
        RowStatus::New => ("New".to_owned(), Tone::Ok),
        RowStatus::Duplicate => ("Duplicate, skipped".to_owned(), Tone::Muted),
        RowStatus::PasswordDiffers => ("Different password".to_owned(), Tone::Caution),
        RowStatus::Invalid(reason) => (format!("Invalid (line {line}): {reason}"), Tone::Warn),
    };
    widgets::pill(ui, &text, tone);
}
