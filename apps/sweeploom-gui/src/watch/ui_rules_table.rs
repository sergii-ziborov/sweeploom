//! The Rules tab's tables and the catalog detail.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use eframe::egui::{self, Align, Layout, RichText, Sense, Vec2};
use egui_extras::Column;

use super::Watch;
use super::catalog::{RULES, Rule};
use super::types::Mute;
use super::ui_parts::{heading, id_chip, panel};
use super::ui_rules_text::{actions, cannot_see, severity_range, status, togglable};
use crate::theme::{self, Tone};
use crate::widgets;

const ROW: f32 = 46.0;
const HEAD: f32 = 26.0;
/// Table width from which the Data column shows.
const DATA_W: f32 = 760.0;
/// Table width from which the Family column shows.
const FAMILY_W: f32 = 640.0;

/// What the user did in the table.
pub(super) enum Evt {
    /// Checkbox.
    Toggle(&'static Rule, bool),
    /// Row click.
    Select(&'static str),
}

/// Alerts per rule that were last seen in the past 7 days.
fn week(watch: &Watch, now: SystemTime) -> HashMap<&'static str, usize> {
    let mut counts = HashMap::new();
    for alert in watch.alerts() {
        let recent = now
            .duration_since(alert.last_seen)
            .is_ok_and(|age| age <= Duration::from_secs(7 * 24 * 3600));
        if recent {
            *counts.entry(alert.rule.id).or_insert(0) += 1;
        }
    }
    counts
}

fn head_cells(header: &mut egui_extras::TableRow<'_, '_>, family: bool, data: bool) {
    let mut cell = |title: &str| {
        header.col(|ui| {
            ui.label(
                RichText::new(title)
                    .size(12.0)
                    .strong()
                    .color(theme::muted(ui)),
            );
        });
    };
    cell("On");
    cell("Rule");
    if family {
        cell("Kind");
    }
    cell("Severity");
    if data {
        cell("Data");
    }
    cell("Status");
    cell("7 days");
}

fn text_cell(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).size(12.5))
            .truncate()
            .selectable(false),
    );
}

#[allow(clippy::too_many_arguments)]
fn rule_row(
    row: &mut egui_extras::TableRow<'_, '_>,
    rule: &'static Rule,
    watch: &Watch,
    bytes: bool,
    week: &HashMap<&'static str, usize>,
    shape: (bool, bool),
    chosen: bool,
    evt: &mut Option<Evt>,
) {
    let on = watch.rule_on(rule.id);
    row.set_selected(chosen);
    row.col(|ui| {
        let mut value = on;
        let can = togglable(rule);
        let response = widgets::check_enabled(ui, &mut value, can);
        if can && response.changed() {
            *evt = Some(Evt::Toggle(rule, value));
        } else if !can {
            response.on_hover_text(status(rule, on, bytes).0);
        }
    });
    row.col(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(
                egui::Label::new(RichText::new(rule.title).size(13.0).strong())
                    .truncate()
                    .selectable(false),
            );
            ui.label(RichText::new(rule.id).size(11.5).color(theme::muted(ui)));
        });
    });
    if shape.0 {
        row.col(|ui| text_cell(ui, rule.family.label()));
    }
    row.col(|ui| text_cell(ui, severity_range(rule.id)));
    if shape.1 {
        row.col(|ui| text_cell(ui, rule.data));
    }
    row.col(|ui| {
        let (label, tone) = status(rule, on, bytes);
        ui.label(RichText::new(label).size(12.5).color(theme::tone(ui, tone)));
    });
    row.col(|ui| {
        let n = week.get(rule.id).copied().unwrap_or(0);
        text_cell(
            ui,
            &if n == 0 {
                "\u{2013}".to_owned()
            } else {
                n.to_string()
            },
        );
    });
    if row.response().clicked() && evt.is_none() {
        *evt = Some(Evt::Select(rule.id));
    }
}

/// The rules table. `body` is the height left for the rows.
pub(super) fn table(
    ui: &mut egui::Ui,
    watch: &Watch,
    bytes: bool,
    selected: Option<&str>,
    body: f32,
) -> Option<Evt> {
    let width = ui.available_width();
    let (family, data) = (width >= FAMILY_W, width >= DATA_W);
    let week = week(watch, SystemTime::now());
    let mut evt = None;
    // A calm selection: the inset well, not the accent block.
    let (well, ink) = (theme::inset(ui), ui.visuals().text_color());
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = well;
    visuals.selection.stroke.color = ink;
    let mut builder = widgets::table(ui, "watch-rules")
        .striped(false)
        .resizable(false)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .max_scroll_height(body)
        .column(Column::exact(40.0))
        .column(Column::remainder().at_least(160.0).clip(true));
    if family {
        builder = builder.column(Column::exact(72.0));
    }
    builder = builder.column(Column::exact(100.0));
    if data {
        builder = builder.column(Column::exact(130.0).clip(true));
    }
    builder
        .column(Column::exact(126.0))
        .column(Column::exact(56.0))
        .header(HEAD, |mut header| head_cells(&mut header, family, data))
        .body(|body| {
            body.rows(ROW, RULES.len(), |mut row| {
                let rule = &RULES[row.index()];
                let chosen = selected == Some(rule.id);
                rule_row(
                    &mut row,
                    rule,
                    watch,
                    bytes,
                    &week,
                    (family, data),
                    chosen,
                    &mut evt,
                );
            });
        });
    evt
}

/// What the catalog says about one rule. True when "back" was clicked.
pub(super) fn detail(ui: &mut egui::Ui, rule: &Rule, size: Vec2, back: bool) -> bool {
    let mut go_back = false;
    panel(ui, size, |ui, _| {
        egui::ScrollArea::vertical()
            .id_salt("watch-rule-detail")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if back && widgets::pointer(ui.link("\u{2039} All rules")).clicked() {
                    go_back = true;
                }
                ui.add(egui::Label::new(RichText::new(rule.title).size(16.0).strong()).wrap());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    widgets::pill(ui, rule.family.label(), Tone::Muted);
                    id_chip(ui, rule.id);
                    widgets::pill(ui, severity_range(rule.id), Tone::Info);
                });
                for (title, text) in [
                    ("Why this matters", rule.why),
                    ("Often harmless when", rule.false_pos),
                    ("What it cannot see", cannot_see(rule)),
                    ("What you can do", actions(rule)),
                ] {
                    heading(ui, title);
                    ui.add(egui::Label::new(RichText::new(text).size(12.5)).wrap());
                }
                heading(ui, "Data it uses");
                ui.label(RichText::new(rule.data).size(12.5));
            });
    });
    go_back
}

/// What a mute stands for, in words.
fn mute_text(mute: &Mute, label: &str) -> String {
    match mute {
        Mute::App(_) => format!("{label}, for all rules"),
        Mute::RuleApp(rule, _) => format!("{label}, for {}", rule.id),
    }
}

/// The mutes table. Returns the position to remove.
pub(super) fn mutes(ui: &mut egui::Ui, watch: &Watch, body: f32) -> Option<usize> {
    if watch.mutes().is_empty() {
        widgets::caption(
            ui,
            "No mutes. Mute an app from an alert's detail; it will show up here.",
        );
        return None;
    }
    let mut remove = None;
    widgets::table(ui, "watch-mutes")
        .striped(false)
        .resizable(false)
        .cell_layout(Layout::left_to_right(Align::Center))
        .max_scroll_height(body)
        .column(Column::remainder().at_least(200.0).clip(true))
        .column(Column::exact(90.0))
        .header(HEAD, |mut header| {
            header.col(|ui| {
                ui.label(
                    RichText::new("Muted")
                        .size(12.0)
                        .strong()
                        .color(theme::muted(ui)),
                );
            });
            header.col(|_| {});
        })
        .body(|body| {
            let items = watch.mutes();
            body.rows(34.0, items.len(), |mut row| {
                let index = row.index();
                let (mute, label) = &items[index];
                row.col(|ui| text_cell(ui, &mute_text(mute, label)));
                row.col(|ui| {
                    if widgets::button(ui, "Remove", true).clicked() {
                        remove = Some(index);
                    }
                });
            });
        });
    remove
}
