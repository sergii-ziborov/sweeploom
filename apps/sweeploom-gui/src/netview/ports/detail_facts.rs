//! The body of the Ports details: why the verdict, and the facts. It comes in
//! three shapes so the pane fits the room it gets without a scroll bar.

use std::time::SystemTime;

use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};

use super::detail::{Event, Facts, WatchState};
use super::row::Row;
use crate::netview::fmt;
use crate::theme;
use crate::widgets;

/// How much room the details have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    /// A tall side panel: every fact, long lines wrap.
    Roomy,
    /// A short side panel: one line per fact and reason, the rest in tooltips.
    Tight,
    /// A band above the table: reasons and facts side by side, one line each.
    Strip,
}

impl Shape {
    /// Long text wraps instead of being cut with the full text in a tooltip.
    fn wraps(self) -> bool {
        self == Self::Roomy
    }
}

/// Reasons and facts, below the actions.
pub(super) fn body(ui: &mut Ui, facts: &Facts, shape: Shape) -> Option<Event> {
    if shape != Shape::Strip {
        reasons(ui, facts.row, shape);
        ui.add_space(8.0);
        return grid(ui, facts, shape);
    }
    let gap = 16.0;
    let width = (ui.available_width() - gap) / 2.0;
    let mut event = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let side = Layout::top_down(Align::Min);
        ui.allocate_ui_with_layout(vec2(width, 0.0), side, |ui| {
            ui.set_width(width);
            reasons(ui, facts.row, shape);
        });
        ui.allocate_ui_with_layout(vec2(width, 0.0), side, |ui| {
            ui.set_width(width);
            event = grid(ui, facts, shape);
        });
    });
    event
}

fn reasons(ui: &mut Ui, row: &Row, shape: Shape) {
    ui.label(
        RichText::new("Why this verdict")
            .size(12.5)
            .color(theme::muted(ui)),
    );
    for reason in &row.assessment.reasons {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("\u{2022}").color(theme::muted(ui)));
            long(ui, reason, shape);
        });
    }
}

/// A line of text: wrapped, or cut to the room with the whole line on hover.
fn long(ui: &mut Ui, text: &str, shape: Shape) {
    if shape.wraps() {
        ui.add(egui::Label::new(text).wrap());
    } else {
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(text);
    }
}

fn name(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
}

fn value(ui: &mut Ui, label: &str, text: &str, shape: Shape) {
    name(ui, label);
    long(ui, text, shape);
    ui.end_row();
}

fn grid(ui: &mut Ui, facts: &Facts, shape: Shape) -> Option<Event> {
    if shape == Shape::Strip {
        return strip_grid(ui, facts);
    }
    let row = facts.row;
    let mut event = None;
    egui::Grid::new("ports-facts")
        .num_columns(2)
        .spacing([14.0, 5.0])
        .show(ui, |ui| {
            name(ui, "Process");
            let label = format!("{} \u{00b7} pid {}", row.shown, row.pid);
            let link = widgets::pointer(ui.link(label));
            // The program is a fact of its own only where there is room for it.
            let link = match (&row.exe, shape.wraps()) {
                (Some(exe), false) => link.on_hover_text(exe.display().to_string()),
                _ => link,
            };
            if link.clicked() {
                event = Some(Event::Inspect);
            }
            ui.end_row();
            let bound = format!("{} ({})", row.bind_text(), row.scope().label());
            value(ui, "Bound to", &bound, shape);
            value(ui, "Firewall", &row.verdict.explain(), shape);
            if shape.wraps() {
                let service = row.known.unwrap_or("No well-known service for this port");
                value(ui, "Service", service, shape);
            }
            value(ui, "First seen", &first_line(row, facts.now), shape);
            value(ui, "Connections", &row.connections.to_string(), shape);
            if let (Some(exe), true) = (&row.exe, shape.wraps()) {
                value(ui, "Program", &exe.display().to_string(), shape);
            }
            if let Some(state) = &facts.watch {
                event = watch_row(ui, state, shape).or(event.take());
            }
        });
    if facts.rewound {
        widgets::caption(ui, "Firewall rules: as of now");
    }
    event
}

fn first_line(row: &Row, now: SystemTime) -> String {
    let age = fmt::age(fmt::since(row.first_seen, now));
    if row.preexisting {
        format!("\u{2264} {age} ago (open before SweepLoom started watching)")
    } else {
        format!("{age} ago")
    }
}

fn watch_row(ui: &mut Ui, state: &WatchState, shape: Shape) -> Option<Event> {
    let mut event = None;
    name(ui, "Watch");
    ui.vertical(|ui| {
        long(ui, &state.text(), shape);
        let (label, found) = match state {
            WatchState::Alert(id, _) => ("Open the alert", Event::Alert(*id)),
            _ => ("Open the rule", Event::Rule),
        };
        if widgets::pointer(ui.link(label)).clicked() {
            event = Some(found);
        }
    });
    ui.end_row();
    event
}

/// The five facts the narrow band has room for, one line each.
fn strip_grid(ui: &mut Ui, facts: &Facts) -> Option<Event> {
    let row = facts.row;
    let mut event = None;
    egui::Grid::new("ports-facts-strip")
        .num_columns(2)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            name(ui, "Process");
            let label = format!("{} \u{00b7} pid {}", row.shown, row.pid);
            let mut link = widgets::pointer(ui.link(label));
            if let Some(exe) = &row.exe {
                link = link.on_hover_text(exe.display().to_string());
            }
            if link.clicked() {
                event = Some(Event::Inspect);
            }
            ui.end_row();
            let bound = format!("{} ({})", row.bind_text(), row.scope().label());
            value(ui, "Bound to", &bound, Shape::Strip);
            value(ui, "Firewall", &row.verdict.explain(), Shape::Strip);
            let seen = first_line(row, facts.now);
            let seen = format!("{seen} \u{00b7} {} connections", row.connections);
            value(ui, "First seen", &seen, Shape::Strip);
            if let Some(state) = &facts.watch {
                name(ui, "Watch");
                ui.horizontal(|ui| {
                    let (label, found) = match state {
                        WatchState::Alert(id, _) => ("Open the alert", Event::Alert(*id)),
                        _ => ("Open the rule", Event::Rule),
                    };
                    if widgets::pointer(ui.link(label)).clicked() {
                        event = Some(found);
                    }
                    ui.add(egui::Label::new(state.short()).truncate())
                        .on_hover_text(state.text());
                });
                ui.end_row();
            }
        });
    if facts.rewound {
        widgets::caption(ui, "Firewall rules: as of now");
    }
    event
}
