//! Process Overview: tiles that open the other tabs, history graphs, facts and
//! the footer with Copy details and Stop. Data in, actions out.

use std::time::Duration;

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};

use super::facts::{self, StopRule};
use super::io_track::IoState;
use super::parts::{self, Tile};
use super::scope::State;
use super::view::{ProcessView, TRACE_WINDOW_MS, Trace};
use super::{Action, InspectTab, Scope, Subject};
use crate::theme::{self, Tone};
use crate::widgets;

const TILE_HEIGHT: f32 = 108.0;
const PLOT_HEIGHT: f32 = 64.0;

/// Height of the footer strip, hairline included.
pub(super) const FOOTER_HEIGHT: f32 = 52.0;

/// Banner, tiles, graphs and facts.
pub(super) fn draw_body(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    if let State::Gone(since) = v.state {
        let text = format!("Exited {} ago. Showing the last sample.", facts::age(since));
        parts::banner(ui, Tone::Caution, &text);
        ui.add_space(theme::MD);
    }
    let tiles = tiles(v);
    match parts::tiles(ui, &tiles, TILE_HEIGHT) {
        Some(2) => actions.push(Action::Tab(InspectTab::Network)),
        Some(3) => actions.push(Action::Tab(InspectTab::Disk)),
        _ => {}
    }
    graphs(ui, v);
    ui.add_space(theme::MD);
    facts(ui, v, actions);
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

fn graphs(ui: &mut egui::Ui, v: &ProcessView<'_>) {
    ui.columns(2, |columns| {
        let cpu_top = v.cpu.values.iter().copied().fold(100.0_f32, f32::max) * 1.05;
        plot(&mut columns[0], "CPU", &v.cpu, cpu_top, 0);
        let ram_top = v
            .ram
            .values
            .iter()
            .copied()
            .fold(0.0_f32, f32::max)
            .max(1.0)
            * 1.1;
        plot(&mut columns[1], "Memory", &v.ram, ram_top, 2);
    });
}

fn plot(ui: &mut egui::Ui, title: &str, trace: &Trace, top: f32, color: usize) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(13.5).strong());
        widgets::caption(ui, "last 10 min");
    });
    ui.add_space(theme::XS);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), PLOT_HEIGHT), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::RADIUS, theme::inset(ui));
    if trace.values.len() < 2 {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            collecting(trace.span),
            egui::FontId::proportional(12.5),
            theme::muted(ui),
        );
        return;
    }
    widgets::paint_series(
        ui,
        rect.shrink2(vec2(6.0, 6.0)),
        &trace.values,
        0.0,
        top,
        theme::series(ui, color),
    );
    if trace.span < TRACE_WINDOW_MS as f64 / 1000.0 - 5.0 {
        widgets::caption(ui, collecting(trace.span));
    }
}

/// "Collecting… 6 s of 10 min", with the span actually covered.
fn collecting(span: f64) -> String {
    format!(
        "Collecting… {} of 10 min",
        facts::age(Duration::from_secs_f64(span))
    )
}

fn facts(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    let process = v.process;
    egui::Grid::new("inspect-facts")
        .num_columns(4)
        .spacing([theme::XL, theme::SM])
        .min_col_width(72.0)
        .show(ui, |ui| {
            fact(ui, "Role", facts::role_of(process.safety_class));
            fact(ui, "Parent", &v.parent);
            ui.end_row();
            fact(ui, "Started", &facts::started_ago(process));
            session_fact(ui, v, actions);
            ui.end_row();
        });
    ui.add_space(theme::SM);
    parts::path_row(ui, "Executable", process.exe.as_deref(), actions);
    parts::path_row(ui, "Directory", process.cwd.as_deref(), actions);
    if let Some(url) = facts::page_url(&process.command) {
        link_row(ui, &url, actions);
    }
    command(ui, v, actions);
}

fn fact(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
    ui.add(egui::Label::new(value).truncate().selectable(true));
}

fn session_fact(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    ui.label(RichText::new("Session").size(12.5).color(theme::muted(ui)));
    let Some(link) = &v.session else {
        ui.label(RichText::new("Not in a session").color(theme::muted(ui)));
        return;
    };
    let text = format!("{} · {} processes", link.title, link.count);
    let label =
        egui::Label::new(RichText::new(text).color(parts::link_color(ui))).sense(Sense::click());
    if widgets::pointer(ui.add(label)).clicked() {
        let scope = Scope::One(v.process.key);
        actions.push(Action::Subject(Subject::Session(link.id), scope));
    }
}

fn link_row(ui: &mut egui::Ui, url: &str, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Page").size(12.5).color(theme::muted(ui)));
        ui.add_space(88.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, "Copy", true).clicked() {
                actions.push(Action::Copy(url.to_owned()));
            }
            ui.add(egui::Label::new(url).truncate().selectable(true));
        });
    });
}

fn command(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    let text = v.process.command.join(" ");
    if text.is_empty() {
        return;
    }
    ui.add_space(theme::XS);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Command").size(12.5).color(theme::muted(ui)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, "Copy", true).clicked() {
                actions.push(Action::Copy(text.clone()));
            }
        });
    });
    egui::Frame::new()
        .fill(theme::inset(ui))
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(RichText::new(&text).monospace().size(12.5))
                    .wrap()
                    .selectable(true),
            );
        });
}

/// Copy details on the left, Stop on the right.
pub(super) fn draw_footer(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        if widgets::button(ui, "Copy details", true).clicked() {
            actions.push(Action::Copy(facts::details_text(v.process, &v.parent)));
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
        if widgets::danger_button(ui, label, running).clicked() {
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
