//! Process Overview: tiles that open the other tabs, history graphs, facts and
//! the footer with Copy details and Stop. Data in, actions out.

use eframe::egui::{self, Align, Layout, RichText, vec2};

use super::facts::{self, StopRule};
use super::io_track::IoState;
use super::parts::{self, Tile};
use super::scope::State;
use super::view::ProcessView;
use super::{Action, InspectTab};
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::fit::Tier;

#[path = "overview_parts.rs"]
mod lower;

/// Height of the footer strip, hairline included.
pub(super) const FOOTER_HEIGHT: f32 = 52.0;

/// Smallest room the body is designed for: the modal body of the smallest
/// window (416) less the footer and padding.
pub(super) const MIN_ROOM: f32 = 334.0;

/// Tile height per tier.
fn tile_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 108.0,
        Tier::Compact => 84.0,
        Tier::Tight => 68.0,
    }
}

/// Banner, tiles, graphs and facts, in fixed-height rows.
pub(super) fn draw_body(
    ui: &mut egui::Ui,
    v: &ProcessView<'_>,
    tier: Tier,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
    if let State::Gone(since) = v.state {
        let text = format!("Exited {} ago. Showing the last sample.", facts::age(since));
        parts::banner_line(
            ui,
            Tone::Caution,
            &text,
            if tier == Tier::Tight { 28.0 } else { 36.0 },
        );
        ui.add_space(theme::SM);
    }
    let tiles = tiles(v);
    match parts::tile_row(ui, &tiles, tile_height(tier), tier) {
        Some(2) => actions.push(Action::Tab(InspectTab::Network)),
        Some(3) => actions.push(Action::Tab(InspectTab::Disk)),
        _ => {}
    }
    ui.add_space(theme::SM);
    lower::graphs(ui, v, tier);
    ui.add_space(theme::SM);
    lower::facts(ui, v, actions);
}
fn tiles(v: &ProcessView<'_>) -> Vec<Tile> {
    let process = v.process;
    let hot = crate::format::cpu_is_hot(process.cpu_percent, v.cores);
    let share = process.rss_bytes as f32 / v.used_ram.max(1) as f32;
    let machine = crate::format::cpu_load(process.cpu_percent, v.cores.max(1))
        .machine_percent
        .unwrap_or(0.0)
        / 100.0;
    let mut memory = Tile::new(
        "Memory",
        crate::format::format_bytes(process.rss_bytes),
        format!("{:.1}% of RAM in use", share * 100.0),
    );
    memory.meter = Some(share);
    let mut cpu = Tile::new(
        "CPU",
        crate::format::cpu_percent_label(process.cpu_percent, v.cores),
        crate::format::cpu_cores_label(process.cpu_percent, v.cores),
    );
    cpu.meter = Some(machine);
    if hot {
        cpu.tone = Tone::Warn;
    }
    vec![memory, cpu, network_tile(v), disk_tile(v)]
}

fn network_tile(v: &ProcessView<'_>) -> Tile {
    let mut tile = if v.flows.ready {
        Tile::new(
            "Network",
            v.flows.open.to_string(),
            format!(
                "{} · {} listening",
                if v.flows.open == 1 {
                    "open flow"
                } else {
                    "open flows"
                },
                v.flows.listening
            ),
        )
    } else {
        Tile::word("Network", "Reading…", "Sockets are being read")
    };
    tile.nav = true;
    tile
}

fn disk_tile(v: &ProcessView<'_>) -> Tile {
    let mut tile = match &v.io {
        IoState::Loading => Tile::word("Disk I/O", "…", "Reading counters"),
        IoState::NotReadable(_) => Tile::word("Disk I/O", "Not readable", "Open the tab for why"),
        IoState::Ready { rates: None, .. } => Tile::word("Disk I/O", "…", "Measuring"),
        IoState::Ready {
            rates: Some((read, write)),
            ..
        } => Tile::new(
            "Disk I/O",
            facts::rate(*read),
            format!("read · {} write", facts::rate(*write)),
        ),
    };
    tile.nav = true;
    tile
}

/// Copy details on the left, Stop on the right.
pub(super) fn draw_footer(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        if widgets::button(ui, "Copy details", true).clicked() {
            let mut text = facts::details_text(v.process, &v.parent);
            if let Some(suffix) = &v.copy_suffix {
                text = format!("{text}\n{suffix}");
            }
            actions.push(Action::Copy(text));
        }
        if let Some(note) = v.note {
            ui.add(
                egui::Label::new(RichText::new(note).size(12.5).color(theme::muted(ui))).truncate(),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            stop_controls(ui, v, actions);
        });
    });
}

fn stop_controls(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    let (label, ask) = match &v.stop {
        StopRule::Stays(text) => {
            widgets::caption(ui, *text);
            return;
        }
        StopRule::Stop { label, ask } => (*label, ask),
    };
    let running = v.state == State::Running;
    if !(running && v.confirm_stop) {
        let mut button = widgets::danger_button(ui, label, running);
        if v.rewound {
            button = button.on_hover_text(
                "Acts on the process as it is now. SweepLoom goes back to live first.",
            );
        }
        if button.clicked() {
            actions.push(Action::ConfirmStop(true));
        }
        return;
    }
    if widgets::danger_button(ui, "Stop", true).clicked() {
        actions.push(Action::Stop(vec![v.process.key]));
    }
    if widgets::button(ui, "Cancel", true).clicked() {
        actions.push(Action::ConfirmStop(false));
    }
    ui.add(egui::Label::new(RichText::new(ask).size(13.0)).truncate());
}
