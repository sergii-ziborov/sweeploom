//! Session Overview body for the Inspector: stats, launch origin, activity,
//! member processes and the explicit terminate action.

use eframe::egui;
use sweeploom_core::{LiveSession, ProcessKey};

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::fit::Tier;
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
    tier: Tier,
) -> Option<ProcessKey> {
    ui.spacing_mut().item_spacing.y = 0.0;
    {
        let processes = app
            .snapshot
            .as_ref()
            .map(|item| item.processes.as_slice())
            .unwrap_or(&[]);
        let index = ProcessIndex::new(processes);
        let (memory_hold, memory_tip) = super::session_memory::note(session, &index);
        let cards = stat_tiles(app, session, &index, &memory_hold);
        stat_row(ui, &cards, tier);
        ui.add_space(theme::XS);
        let note = egui::RichText::new(super::session_memory::caption(session.processes.len()))
            .size(12.5)
            .color(theme::muted(ui));
        ui.add(egui::Label::new(note).truncate())
            .on_hover_text(&memory_tip);
    }
    ui.add_space(theme::SM);
    let part = part_switch(app, ui, session);
    ui.add_space(theme::SM);
    let mut opened = None;
    widgets::fit::trailing(ui, actions_height(app, session), |ui, _| {
        ui.spacing_mut().item_spacing.y = 0.0;
        match part {
            Part::Members => opened = session_members::draw(app, ui, session),
            Part::Tabs => super::session_tabs::draw(app, ui, session),
            Part::Activity => session_observe::compact(app, ui, session),
            Part::Details => {
                let processes = super::overview::processes_of(app);
                let index = ProcessIndex::new(processes);
                info::draw_identity(app, ui, session, &index);
            }
        }
    });
    ui.add_space(theme::SM);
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

/// The parts of a session Overview, one shown at a time under the stat row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Members,
    Tabs,
    Activity,
    Details,
}

fn part_switch(app: &SweepLoomApp, ui: &mut egui::Ui, session: &LiveSession) -> Part {
    let key = egui::Id::new("session-part");
    let mut part = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0);
    let label = format!("Members {}", session.processes.len());
    let tabs = super::session_tabs::applies(app, session);
    if part == 3 && !tabs {
        part = 0;
    }
    widgets::row(ui, 28.0, |ui| {
        let mut options = vec![(0, label.as_str())];
        if tabs {
            options.push((3, super::session_tabs::label(session)));
        }
        options.extend([(1, "Activity"), (2, "Details")]);
        widgets::segmented(ui, &mut part, &options);
    });
    ui.data_mut(|data| data.insert_temp(key, part));
    match part {
        3 => Part::Tabs,
        1 => Part::Activity,
        2 => Part::Details,
        _ => Part::Members,
    }
}

/// Room the terminate controls under the part need: the button, and what a
/// pending confirmation, a warning or a message adds.
fn actions_height(app: &SweepLoomApp, session: &LiveSession) -> f32 {
    if session.safety.terminate_disabled {
        return 28.0;
    }
    let mut height = 8.0;
    if session.kind != sweeploom_core::SessionKind::Browser {
        height += 28.0;
    }
    if app.confirm_terminate {
        height += 64.0;
    } else if app.action_message.is_some() {
        height += 22.0;
    }
    if app.pending_force.is_some() {
        height += 58.0;
    }
    if session.project.is_some() {
        height += 22.0;
    }
    height
}

/// Stat tiles in one row of fixed height.
fn stat_row(ui: &mut egui::Ui, cards: &[StatTile], tier: Tier) {
    let height = match tier {
        Tier::Roomy => 108.0,
        Tier::Compact => 96.0,
        Tier::Tight => 76.0,
    };
    let gap = theme::MD;
    let width =
        ((ui.available_width() - gap * (cards.len() - 1) as f32) / cards.len() as f32).floor();
    widgets::row(ui, height, |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for card in cards {
            widgets::fit_tile(ui, card, egui::vec2(width, height));
        }
    });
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
