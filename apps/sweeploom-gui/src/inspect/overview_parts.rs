//! The lower half of the process Overview: the two history graphs and the
//! facts. Every row has a fixed height, so the whole page fits its tier.

use std::time::Duration;

use eframe::egui::{self, RichText, Sense, vec2};

use crate::inspect::view::{ProcessView, TRACE_WINDOW_MS, Trace};
use crate::inspect::{Action, Scope, Subject, facts, parts};
use crate::theme;
use crate::widgets::fit::Tier;
use crate::widgets::{self, row};

/// Height of one fact row.
pub(super) const ROW: f32 = 22.0;
const LABEL_W: f32 = 84.0;

/// Height of the plot per tier.
fn plot_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 64.0,
        Tier::Compact => 48.0,
        Tier::Tight => 40.0,
    }
}

/// CPU and memory side by side, each a label line over a plot.
pub(super) fn graphs(ui: &mut egui::Ui, v: &ProcessView<'_>, tier: Tier) {
    let gap = theme::LG;
    let width = (ui.available_width() - gap) / 2.0;
    let cpu_top = v.cpu.values.iter().copied().fold(100.0_f32, f32::max) * 1.05;
    let ram_peak = v.ram.values.iter().copied().fold(0.0_f32, f32::max);
    let height = 18.0 + theme::XS + plot_height(tier);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, 0.0);
        for (title, trace, top, color) in [
            ("CPU", &v.cpu, cpu_top, 0),
            ("Memory", &v.ram, ram_peak.max(1.0) * 1.1, 2),
        ] {
            ui.allocate_ui_with_layout(
                vec2(width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| plot(ui, title, trace, top, (color, plot_height(tier))),
            );
        }
    });
}

fn plot(ui: &mut egui::Ui, title: &str, trace: &Trace, top: f32, (color, height): (usize, f32)) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let collecting = trace.span < TRACE_WINDOW_MS as f64 / 1000.0 - 5.0;
    row(ui, 18.0, |ui| {
        ui.label(RichText::new(title).size(13.5).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let note = if let Some(note) = trace.note {
                note.to_owned()
            } else if trace.mark.is_some() {
                "dimmed after the moment shown".to_owned()
            } else if collecting {
                collecting_text(trace.span)
            } else {
                "last 10 min".to_owned()
            };
            widgets::caption(ui, note);
        });
    });
    ui.add_space(theme::XS);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme::RADIUS, theme::inset(ui));
    if trace.values.len() < 2 {
        return;
    }
    let inner = rect.shrink2(vec2(6.0, 6.0));
    widgets::paint_series(ui, inner, &trace.values, 0.0, top, theme::series(ui, color));
    if let Some(mark) = trace.mark {
        mark_moment(ui, rect, inner, mark);
    }
}

/// Rewound: dim what came after the moment shown and draw a 1-px mark at it.
fn mark_moment(ui: &egui::Ui, rect: egui::Rect, inner: egui::Rect, mark: f32) {
    let x = inner.left() + inner.width() * mark.clamp(0.0, 1.0);
    let after = egui::Rect::from_min_max(egui::pos2(x, rect.top()), rect.max);
    let dim = theme::chrome();
    let alpha = if ui.visuals().dark_mode { 110 } else { 90 };
    let veil = egui::Color32::from_rgba_unmultiplied(dim.r(), dim.g(), dim.b(), alpha);
    ui.painter().rect_filled(after, theme::RADIUS, veil);
    let line = egui::Stroke::new(1.0_f32, theme::accent());
    ui.painter().vline(x, rect.y_range(), line);
}

/// "Collecting… 6 s of 10 min", with the span actually covered.
fn collecting_text(span: f64) -> String {
    format!(
        "Collecting… {} of 10 min",
        facts::age(Duration::from_secs_f64(span))
    )
}

/// Role and parent, start and session, then the paths and the command, one
/// 22 pt row each. Long values are cut and carry their full text in a tooltip.
pub(super) fn facts(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    let process = v.process;
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.spacing_mut().interact_size.y = ROW;
    ui.spacing_mut().button_padding.y = 2.0;
    let half = (ui.available_width() - theme::LG) / 2.0;
    pair(
        ui,
        half,
        ("Role", facts::role_of(process.safety_class)),
        |ui| {
            fact(ui, "Parent", &v.parent);
        },
    );
    pair(ui, half, ("Started", &facts::started_ago(process)), |ui| {
        session_fact(ui, v, actions);
    });
    path_row(ui, "Executable", process.exe.as_deref(), actions);
    path_row(ui, "Directory", process.cwd.as_deref(), actions);
    if let Some(url) = facts::page_url(&process.command) {
        copy_row(ui, "Page", &url, false, actions);
    }
    let text = process.command.join(" ");
    if !text.is_empty() {
        copy_row(ui, "Command", &text, true, actions);
    }
}

fn pair(ui: &mut egui::Ui, half: f32, left: (&str, &str), right: impl FnOnce(&mut egui::Ui)) {
    row(ui, ROW, |ui| {
        ui.spacing_mut().item_spacing.x = theme::LG;
        ui.allocate_ui_with_layout(
            vec2(half, ROW),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| fact(ui, left.0, left.1),
        );
        ui.allocate_ui_with_layout(
            vec2(half, ROW),
            egui::Layout::left_to_right(egui::Align::Center),
            right,
        );
    });
}

fn label(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(LABEL_W, ROW), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(12.5),
        theme::muted(ui),
    );
}

fn fact(ui: &mut egui::Ui, name: &str, value: &str) {
    label(ui, name);
    ui.add(egui::Label::new(value).truncate().selectable(true))
        .on_hover_text(value);
}

fn session_fact(ui: &mut egui::Ui, v: &ProcessView<'_>, actions: &mut Vec<Action>) {
    label(ui, "Session");
    let Some(link) = &v.session else {
        ui.label(RichText::new("Not in a session").color(theme::muted(ui)));
        return;
    };
    let text = format!("{} · {} processes", link.title, link.count);
    let item = egui::Label::new(RichText::new(text).color(parts::link_color(ui)))
        .truncate()
        .sense(Sense::click());
    if widgets::pointer(ui.add(item)).clicked() {
        let scope = Scope::One(v.process.key);
        actions.push(Action::Subject(Subject::Session(link.id), scope));
    }
}

fn path_row(
    ui: &mut egui::Ui,
    name: &str,
    path: Option<&std::path::Path>,
    actions: &mut Vec<Action>,
) {
    row(ui, ROW, |ui| {
        label(ui, name);
        let Some(path) = path else {
            ui.label(RichText::new("Not readable").color(theme::muted(ui)));
            return;
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::button(ui, &parts::reveal_label(), true).clicked() {
                actions.push(Action::OpenPath(path.to_path_buf()));
            }
            if widgets::button(ui, "Copy", true).clicked() {
                actions.push(Action::Copy(crate::format::short_path(path)));
            }
            let text = crate::format::short_path(path);
            let size = vec2(ui.available_width(), ROW);
            ui.allocate_ui_with_layout(
                size,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(egui::Label::new(text).truncate().selectable(true))
                        .on_hover_text(crate::format::short_path(path));
                },
            );
        });
    });
}

/// A value on one line, cut to fit, with Copy on the right.
fn copy_row(ui: &mut egui::Ui, name: &str, value: &str, mono: bool, actions: &mut Vec<Action>) {
    row(ui, ROW, |ui| {
        label(ui, name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::button(ui, "Copy", true).clicked() {
                actions.push(Action::Copy(value.to_owned()));
            }
            let size = vec2(ui.available_width(), ROW);
            ui.allocate_ui_with_layout(
                size,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let text = if mono {
                        RichText::new(value).monospace().size(12.5)
                    } else {
                        RichText::new(value)
                    };
                    ui.add(egui::Label::new(text).truncate().selectable(true))
                        .on_hover_text(value);
                },
            );
        });
    });
}
