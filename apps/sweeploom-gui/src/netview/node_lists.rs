//! The node modal's Alerts tab and the member list of an Other node.

use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, vec2};
use egui_extras::Column;

use super::fmt;
use super::node::{NodeAction, NodeRef};
use super::node_modal::View;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::{self, fit};

const ROW_H: f32 = 26.0;

fn severity(level: crate::watch::Severity) -> &'static str {
    match level {
        crate::watch::Severity::High => "High",
        crate::watch::Severity::Medium => "Medium",
        crate::watch::Severity::Low => "Low",
        crate::watch::Severity::Info => "Info",
    }
}

/// Watch alerts about the node.
pub(super) fn alerts(ui: &mut Ui, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let list = &view.cooked.alerts;
    let now = view
        .net
        .history
        .now()
        .unwrap_or_else(std::time::SystemTime::now);
    fit::trailing(ui, 0.0, |ui, body| {
        widgets::table(ui, &format!("node-alerts-{}", view.open.serial))
            .striped(false)
            .resizable(false)
            .cell_layout(Layout::left_to_right(Align::Center))
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .column(Column::exact(22.0))
            .column(Column::remainder().at_least(120.0).clip(true))
            .column(Column::exact(96.0))
            .column(Column::exact(84.0))
            .body(|body| {
                body.rows(46.0, list.len(), |mut row| {
                    let alert = &list[row.index()];
                    row.col(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                        ui.painter().circle_filled(
                            rect.center(),
                            4.5,
                            theme::tone(ui, alert.severity.tone()),
                        );
                    });
                    row.col(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let title = RichText::new(&alert.title).strong();
                            ui.add(egui::Label::new(title).truncate().selectable(false));
                            let tone = theme::tone(ui, alert.severity.tone());
                            let level = RichText::new(severity(alert.severity)).size(12.0);
                            ui.label(level.color(tone));
                        });
                    });
                    row.col(|ui| {
                        let ago = format!("{} ago", fmt::age(fmt::since(alert.last_seen, now)));
                        ui.label(RichText::new(ago).size(12.5).color(theme::muted(ui)));
                    });
                    row.col(|ui| {
                        if widgets::link_chip(ui, "Open \u{203a}").clicked() {
                            actions.push(NodeAction::Alert(alert.id));
                        }
                    });
                });
            });
    });
}

/// The folded names of an Other node. A click opens that member.
pub(super) fn members(ui: &mut Ui, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let NodeRef::Other { col, also, .. } = &view.open.node else {
        return;
    };
    let facts = &view.cooked.facts;
    let by_bytes = view.open.bytes && view.net.history.bytes_available();
    fit::trailing(ui, 0.0, |ui, body| {
        widgets::table(ui, &format!("node-members-{}", view.open.serial))
            .striped(true)
            .resizable(false)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .column(Column::remainder().at_least(160.0).clip(true))
            .column(Column::exact(100.0))
            .column(Column::exact(28.0))
            .header(ROW_H, |mut header| {
                let title = match col {
                    0 => "App",
                    1 => "Service",
                    _ => "Destination",
                };
                header.col(|ui| {
                    ui.label(RichText::new(title).strong());
                });
                header.col(|ui| {
                    ui.label(
                        RichText::new(if by_bytes { "Traffic" } else { "Connections" }).strong(),
                    );
                });
                header.col(|_| {});
            })
            .body(|body| {
                body.rows(ROW_H, facts.rows.len(), |mut row| {
                    let item = &facts.rows[row.index()];
                    row.col(|ui| {
                        ui.add(egui::Label::new(&item.name).truncate().selectable(false));
                        if also.contains(&item.name) {
                            ui.label(
                                RichText::new("(also shown on its own)")
                                    .size(12.0)
                                    .color(theme::muted(ui)),
                            );
                        }
                    });
                    row.col(|ui| {
                        let text = match (by_bytes, item.bytes) {
                            (true, Some(bytes)) => format_bytes(bytes),
                            _ => item.count.to_string(),
                        };
                        ui.label(text);
                    });
                    row.col(|ui| {
                        ui.label(RichText::new("\u{203a}").size(16.0).color(theme::muted(ui)));
                    });
                    if widgets::pointer(row.response()).clicked() {
                        actions.push(NodeAction::Member(member_ref(*col, item)));
                    }
                });
            });
    });
}

fn member_ref(col: u8, item: &super::node_facts::MemberRow) -> NodeRef {
    match col {
        0 => NodeRef::App {
            name: item.name.clone(),
            rep: item.rep.unwrap_or(sweeploom_core::ProcessKey {
                pid: 0,
                started_at_unix_ms: 0,
            }),
        },
        1 => NodeRef::Service {
            label: item.name.clone(),
        },
        _ => NodeRef::Dest {
            group: item.name.clone(),
        },
    }
}
