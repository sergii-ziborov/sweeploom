//! Observed RAM/CPU/disk for a selected session. Never back-filled.

use eframe::egui::{self, RichText};
use sweeploom_core::LiveSession;
use sweeploom_history::{summarize_cpu, summarize_rss};

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;

/// The Activity part of a session: CPU and memory trends, then one line each
/// for the host, the disk and the network.
pub fn compact(app: &SweepLoomApp, ui: &mut egui::Ui, session: &LiveSession) {
    draw_history(app, ui, session);
    ui.add_space(theme::SM);
    let mut lines = Vec::new();
    let mut host = None;
    if let Some(snapshot) = &app.snapshot {
        let memory = snapshot.memory;
        let available = memory
            .available_bytes
            .max(memory.total_bytes.saturating_sub(memory.used_bytes));
        host = Some(super::session_pressure::share_line(
            session,
            memory.used_bytes,
            memory.total_bytes,
            snapshot.cpu.usage_percent,
            crate::widgets::logical_cores(ui.ctx()),
        ));
        lines.push((
            "Host",
            format!(
                "CPU {:.0}% · memory {} of {} in use",
                snapshot.cpu.usage_percent,
                format_bytes(memory.total_bytes.saturating_sub(available)),
                format_bytes(memory.total_bytes)
            ),
        ));
    }
    lines.push((
        "Disk",
        format!(
            "Read {} · Write {} this interval",
            format_bytes(session.disk.read_bytes),
            format_bytes(session.disk.write_bytes)
        ),
    ));
    lines.push(("Network", network_line(session)));
    for (name, text) in lines {
        crate::widgets::row(ui, 20.0, |ui| {
            ui.add_sized(
                [72.0, 18.0],
                egui::Label::new(RichText::new(name).color(theme::muted(ui))),
            );
            let tip = host.as_deref().filter(|_| name == "Host").unwrap_or(&text);
            ui.add(egui::Label::new(&text).truncate())
                .on_hover_text(tip);
        });
    }
}
fn draw_history(app: &SweepLoomApp, ui: &mut egui::Ui, session: &LiveSession) {
    let mut rings = Vec::with_capacity(session.processes.len());
    for key in &session.processes {
        if let Some(history) = app.history.get(*key) {
            rings.push(&history.fast);
        }
    }
    if rings.len() != session.processes.len() {
        ui.label(
            RichText::new(format!(
                "History incomplete: {} of {} processes tracked. Live totals are shown in the table.",
                rings.len(),
                session.processes.len()
            ))
            .size(12.5)
            .color(theme::muted(ui)),
        );
        ui.add_space(theme::SM);
        return;
    }
    let folded = sweeploom_history::fold_rings(&rings, 40);
    let Some(last) = folded.last() else {
        ui.label(
            RichText::new("Collecting CPU and memory history…").color(crate::theme::muted(ui)),
        );
        return;
    };
    let rss = summarize_rss(&folded);
    let cpu = summarize_cpu(&folded, &[], last.at_unix_ms);
    let logical_cores = crate::widgets::logical_cores(ui.ctx());
    crate::widgets::pair(
        ui,
        ("session-trends", session.id.0),
        crate::widgets::panel_frame,
        |ui| {
            trend(
                ui,
                "CPU",
                &format!(
                    "peak {}",
                    crate::format::cpu_percent_label(cpu.peak, logical_cores)
                ),
                &folded,
                |item| item.cpu_percent,
                theme::series(ui, 0),
            );
            crate::widgets::caption(
                ui,
                format!(
                    "5m avg {} · 1h avg {}",
                    avg_label(cpu.avg_5m, logical_cores),
                    avg_label(cpu.avg_1h, logical_cores)
                ),
            )
            .on_hover_text("An average stays unavailable until enough activity has been observed. Missing history is not zero usage.");
        },
        |ui| {
            trend(
                ui,
                "Memory",
                &format!("peak {}", format_bytes(rss.peak)),
                &folded,
                |item| item.rss_bytes as f32,
                theme::series(ui, 2),
            );
            crate::widgets::caption(
                ui,
                format!(
                    "Started at {} · {} observed samples",
                    format_bytes(rss.first),
                    rss.fast_samples
                ),
            );
        },
    );
}

fn trend(
    ui: &mut egui::Ui,
    title: &str,
    peak: &str,
    folded: &[sweeploom_history::Sample],
    pick: fn(&sweeploom_history::Sample) -> f32,
    color: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{title} trend")).size(13.5).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            crate::widgets::caption(ui, peak);
        });
    });
    ui.add_space(theme::SM);
    let values: Vec<f32> = folded.iter().map(pick).collect();
    crate::widgets::sparkline_max(
        ui,
        &values,
        egui::vec2(ui.available_width(), 44.0),
        color,
        None,
    );
    ui.add_space(theme::XS);
}

fn avg_label(value: Option<f32>, logical_cores: usize) -> String {
    value
        .map(|cpu| crate::format::cpu_percent_label(cpu, logical_cores))
        .unwrap_or_else(|| "Not enough history".into())
}

fn network_line(session: &LiveSession) -> String {
    let ports = if !session.network.connections_available {
        "Unavailable on this OS".to_owned()
    } else if session.network.listening_ports.is_empty() {
        "no listening ports observed".to_owned()
    } else {
        let list: Vec<String> = session
            .network
            .listening_ports
            .iter()
            .map(u16::to_string)
            .collect();
        format!("listening on {}", list.join(", "))
    };
    if session.network.byte_rate_available {
        format!(
            "{ports} · received {} · sent {}",
            format_bytes(session.network.observed_rx_bytes),
            format_bytes(session.network.observed_tx_bytes)
        )
    } else {
        ports
    }
}
