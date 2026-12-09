//! Session Overview body for the Inspector: stats, launch origin, activity,
//! member processes and the explicit terminate action.

use eframe::egui;
use sweeploom_core::{LiveSession, ProcessKey};

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::{self, StatTile, TileViz, Tone};

use super::session_actions;
use super::session_label;
use super::session_lookup::ProcessIndex;
use super::session_members;
use super::session_observe;

#[path = "session_detail_info.rs"]
mod info;

/// Everything below the modal header for one session. Returns the member the
/// user clicked, so the modal can narrow its scope to it.
pub(super) fn body(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    session: &LiveSession,
) -> Option<ProcessKey> {
    {
        let processes = app
            .snapshot
            .as_ref()
            .map(|item| item.processes.as_slice())
            .unwrap_or(&[]);
        let index = ProcessIndex::new(processes);
        let (memory_hold, memory_tip) = super::session_memory::note(session, &index);
        widgets::stat_row(ui, &stat_tiles(app, session, &index, &memory_hold), 170.0);
        ui.add_space(theme::XS);
        widgets::caption(ui, &memory_tip);
        info::draw_identity(app, ui, session, &index);
    }
    ui.add_space(theme::LG);
    widgets::section_heading(ui, "Activity");
    session_observe::draw(app, ui, session);
    let opened = session_members::draw(app, ui, session);
    ui.add_space(theme::MD);
    ui.separator();
    ui.add_space(theme::XS);
    if session.safety.terminate_disabled {
        ui.label(
            egui::RichText::new("Terminate disabled (system-critical).")
                .color(theme::tone(ui, Tone::Warn)),
        );
    }
    session_actions::draw(app, ui, session);
    let _ = session_actions::draw_force(app, ui);
    opened
}

/// Stat tiles of a session that has left the sample: the last numbers seen.
pub(super) fn frozen(ui: &mut egui::Ui, session: &LiveSession) {
    let tile = |label: &str, value: String, sub: String| StatTile {
        icon: None,
        label: label.into(),
        value,
        sub,
        tone: Tone::Neutral,
        viz: TileViz::None,
    };
    let cores = crate::widgets::logical_cores(ui.ctx());
    let tiles = [
        tile(
            "Memory",
            format_bytes(session.rss_bytes),
            "last sample".to_owned(),
        ),
        tile(
            "CPU",
            crate::format::cpu_percent_label(session.cpu_percent, cores),
            "last sample".to_owned(),
        ),
        tile(
            "Processes",
            session.processes.len().to_string(),
            session.kind.label().to_owned(),
        ),
    ];
    widgets::stat_row(ui, &tiles, 170.0);
}

fn stat_tiles(
    app: &SweepLoomApp,
    session: &LiveSession,
    index: &ProcessIndex<'_>,
    hold: &str,
) -> Vec<StatTile> {
    let root = session_label::root(session, index);
    let node_count = session_label::node_count(session, index);
    let (used, cores) = app
        .snapshot
        .as_ref()
        .map_or((0, 1), |s| (s.memory.used_bytes, s.cpu.cores.len().max(1)));
    let ram_share = session.rss_bytes as f32 / used.max(1) as f32;
    let machine = crate::format::cpu_load(session.cpu_percent, cores)
        .machine_percent
        .unwrap_or(0.0)
        / 100.0;
    let tile = |label: &str, value: String, sub: String, tone, viz| StatTile {
        icon: None,
        label: label.into(),
        value,
        sub,
        tone,
        viz,
    };
    vec![
        tile(
            "Memory",
            format_bytes(session.rss_bytes),
            hold.to_owned(),
            Tone::Neutral,
            TileViz::Meter(ram_share),
        ),
        tile(
            "CPU",
            crate::format::cpu_percent_label(session.cpu_percent, cores),
            crate::format::cpu_cores_label(session.cpu_percent, cores),
            if crate::format::cpu_is_hot(session.cpu_percent, cores) {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            TileViz::Meter(machine),
        ),
        tile(
            "Processes",
            session.processes.len().to_string(),
            format!("{node_count} Node processes"),
            Tone::Neutral,
            TileViz::None,
        ),
        tile(
            "Running for",
            root.map(|p| session_label::duration(p.runtime))
                .unwrap_or_else(|| "Unavailable".into()),
            root.map(|p| format!("Root PID {}", p.pid))
                .unwrap_or_else(|| session.kind.label().into()),
            Tone::Neutral,
            TileViz::None,
        ),
    ]
}

pub(super) fn field(ui: &mut egui::Ui, label: &str, value: impl Into<String>) {
    ui.label(egui::RichText::new(label).color(theme::muted(ui)));
    ui.add(egui::Label::new(value.into()).wrap().selectable(true));
    ui.end_row();
}
