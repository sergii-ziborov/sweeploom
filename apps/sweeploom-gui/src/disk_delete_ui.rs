//! Progress and cancellation for the active permanent-deletion worker.
use std::sync::atomic::Ordering;

use eframe::egui::{self, RichText};

use super::delete::Job;
use crate::theme;
use crate::widgets;

pub(super) fn show(ctx: &egui::Context, job: &mut Job) {
    if !job.busy() {
        return;
    }
    let mut cancel = false;
    egui::Modal::new(egui::Id::new("disk-delete-progress")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Deleting selected items…")
                    .size(17.0)
                    .strong(),
            );
        });
        ui.add_space(theme::SM);
        let count = job.progress.as_ref().map_or(0, |progress| progress.deleted);
        ui.label(format!("{count} entries removed"));
        if let Some(path) = job
            .progress
            .as_ref()
            .and_then(|progress| progress.current.as_ref())
        {
            ui.add(
                egui::Label::new(crate::format::short_path(path))
                    .truncate()
                    .selectable(false),
            );
        }
        ui.add_space(theme::SM);
        widgets::caption(
            ui,
            "Cancellation stops new work. Entries already removed cannot be restored.",
        );
        ui.add_space(theme::MD);
        if widgets::danger_button(ui, "Cancel deletion", true).clicked() {
            cancel = true;
        }
    });
    if cancel {
        job.cancel.store(true, Ordering::Relaxed);
    }
}
