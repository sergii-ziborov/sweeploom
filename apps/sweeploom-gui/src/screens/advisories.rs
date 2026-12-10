//! OSV advisories for packages this machine can name.

use std::time::Duration;

use crossbeam_channel::unbounded;
use egui_extras::{Column, TableBuilder};

use sweeploom_osv::Report;

use crate::app::SweepLoomApp;
use crate::widgets;
use eframe::egui;

/// OSV check state: the last report, the last error, and the running check.
#[derive(Default)]
pub struct AdvisoryState {
    /// Result of the last finished check.
    pub report: Option<Report>,
    /// Why the last check failed.
    pub error: Option<String>,
    /// Present while a check runs.
    pub rx: Option<crossbeam_channel::Receiver<Result<Report, String>>>,
}

/// Advisories screen. The check runs only after Check is pressed.
pub fn ui_advisories(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    widgets::caption(
        ui,
        "Check sends the package name, version, and ecosystem to api.osv.dev. Paths stay on this machine. Homebrew formulae and Mac applications are not an OSV ecosystem and are not sent.",
    );
    if crate::edition::STORE {
        ui.label("The App Store edition does not query OSV.");
        return;
    }
    poll(app, ui);
    let running = app.advisory.rx.is_some();
    if widgets::button(ui, "Check", !running).clicked() {
        start(app);
    }
    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Asking OSV…");
        });
    }
    if let Some(error) = &app.advisory.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if let Some(report) = &app.advisory.report {
        show(ui, report);
    }
}

fn start(app: &mut SweepLoomApp) {
    if app.advisory.rx.is_some() || crate::edition::STORE {
        return;
    }
    app.advisory.error = None;
    let home = app.locations.home.clone();
    let (tx, rx) = unbounded();
    let spawned = std::thread::Builder::new()
        .name("sweeploom-osv".into())
        .spawn(move || {
            let _ = tx.send(sweeploom_osv::check(&home));
        });
    if spawned.is_err() {
        app.advisory.error = Some("Could not start the OSV check.".to_owned());
        return;
    }
    app.advisory.rx = Some(rx);
}

fn poll(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(rx) = app.advisory.rx.clone() else {
        return;
    };
    match rx.try_recv() {
        Ok(Ok(report)) => {
            app.advisory.report = Some(report);
            app.advisory.error = None;
            app.advisory.rx = None;
        }
        Ok(Err(error)) => {
            app.advisory.error = Some(error);
            app.advisory.rx = None;
        }
        Err(crossbeam_channel::TryRecvError::Empty) => {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            app.advisory.error = Some("The check stopped before it finished.".to_owned());
            app.advisory.rx = None;
        }
    }
}

fn show(ui: &mut egui::Ui, report: &Report) {
    for note in &report.notes {
        widgets::caption(ui, note);
    }
    if report.hits.is_empty() {
        ui.label("No known OSV advisories for the packages SweepLoom could name.");
        return;
    }
    table(ui, report);
}

fn table(ui: &mut egui::Ui, report: &Report) {
    let hits = &report.hits;
    let height = widgets::table_scroll_height(ui);
    TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .max_scroll_height(height)
        .column(Column::initial(160.0).at_least(100.0).clip(true))
        .column(Column::initial(140.0).at_least(80.0).clip(true))
        .column(Column::exact(76.0))
        .column(Column::initial(190.0).at_least(120.0).clip(true))
        .column(Column::exact(72.0))
        .column(Column::remainder().at_least(140.0).clip(true))
        .header(28.0, |mut header| {
            for title in [
                "Package", "Version", "Source", "Advisory", "Severity", "Summary",
            ] {
                header.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(widgets::TABLE_ROW, hits.len(), |mut row| {
                let hit = &hits[row.index()];
                row.col(|ui| {
                    ui.label(&hit.package);
                });
                row.col(|ui| {
                    ui.label(&hit.version);
                });
                row.col(|ui| {
                    ui.label(&hit.source);
                });
                row.col(|ui| {
                    ui.label(&hit.id);
                });
                row.col(|ui| {
                    ui.label(word(&hit.severity));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&hit.summary).truncate())
                        .on_hover_text(&hit.summary);
                });
            });
        });
}

fn word(text: &str) -> &str {
    if text.is_empty() { "—" } else { text }
}
