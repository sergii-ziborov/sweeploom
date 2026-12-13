//! Overview of a process that is not running: a banner and the facts SweepLoom kept.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, RichText};

use super::Ghost;
use super::facts;
use super::parts;
use super::view::Trace;
use crate::theme::{self, Tone};
use crate::widgets;

/// Time from `ended` to `now` (the time views format ages against), for the
/// banner and the header subtitle.
pub(super) fn ended_ago(ghost: &Ghost, now: SystemTime) -> Option<Duration> {
    now.duration_since(ghost.ended?).ok()
}

/// "Ended 12 min ago", or "No longer running" when the end time is unknown.
pub(super) fn ended_text(ghost: &Ghost, now: SystemTime) -> String {
    ended_ago(ghost, now).map_or_else(
        || "No longer running".to_owned(),
        |since| format!("Ended {} ago", facts::age(since)),
    )
}

/// Banner and facts. `cpu` and `ram` come from history when the key is still there.
pub(super) fn draw_body(
    ui: &mut egui::Ui,
    ghost: &Ghost,
    (cpu, ram): (&Trace, &Trace),
    now: SystemTime,
) {
    parts::banner(ui, Tone::Caution, &ended_text(ghost, now));
    ui.add_space(theme::MD);
    if cpu.values.len() >= 2 && ram.values.len() >= 2 {
        ui.columns(2, |columns| {
            history_plot(&mut columns[0], "CPU", cpu, 100.0, 0);
            let top = ram.values.iter().copied().fold(1.0_f32, f32::max) * 1.1;
            history_plot(&mut columns[1], "Memory", ram, top, 2);
        });
        ui.add_space(theme::MD);
    }
    let started = now.duration_since(ghost.started).map_or_else(
        |_| "Unknown".to_owned(),
        |since| format!("{} ago", facts::age(since)),
    );
    egui::Grid::new("inspect-ghost-facts")
        .num_columns(2)
        .spacing([theme::XL, theme::SM])
        .show(ui, |ui| {
            row(ui, "Name", &ghost.name);
            row(ui, "Pid", &ghost.pid.to_string());
            row(ui, "Started", &started);
        });
    ui.add_space(theme::MD);
    widgets::caption(
        ui,
        "The executable, directory and command are only read while a process runs.",
    );
}

fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
    ui.add(egui::Label::new(value).selectable(true));
    ui.end_row();
}

fn history_plot(ui: &mut egui::Ui, title: &str, trace: &Trace, top: f32, color: usize) {
    ui.label(RichText::new(title).size(13.5).strong());
    ui.add_space(theme::XS);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 64.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::RADIUS, theme::inset(ui));
    widgets::paint_series(
        ui,
        rect.shrink2(egui::vec2(6.0, 6.0)),
        &trace.values,
        0.0,
        top,
        theme::series(ui, color),
    );
}
