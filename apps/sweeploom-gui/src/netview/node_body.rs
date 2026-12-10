//! The node modal's pages: Details, Connections, Alerts and the member list of
//! an Other node.

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{self, Color32, FontId, RichText, Sense, Ui, pos2, vec2};

use super::node::{NodeAction, NodeRef, NodeTab};
use super::node_modal::View;
use super::node_rows::{Row, rows};
use super::node_text;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme;
use crate::widgets;

/// "‹ Other (7)": back to the Other node a member was opened from.
pub(super) fn back_link(ui: &mut Ui, label: &str, actions: &mut Vec<NodeAction>) {
    let link = if ui.visuals().dark_mode {
        theme::accent_soft()
    } else {
        Color32::from_rgb(133, 86, 15)
    };
    let text = RichText::new(format!("\u{2039} {label}"))
        .size(12.5)
        .color(link);
    let response = ui.add_sized(
        vec2(ui.available_width(), 20.0),
        egui::Label::new(text)
            .sense(Sense::click())
            .selectable(false),
    );
    if widgets::pointer(response).clicked() {
        actions.push(NodeAction::Back);
    }
}

/// Section label in the sidebar's style: small, muted, upper case.
fn heading(ui: &mut Ui, text: &str) {
    let text = RichText::new(text.to_uppercase())
        .size(11.0)
        .color(theme::muted(ui));
    ui.label(text);
    ui.add_space(4.0);
}

/// Details: what the node is, its facts, and a line about Watch alerts.
pub(super) fn details(ui: &mut Ui, view: &View<'_>, actions: &mut Vec<NodeAction>) {
    let (node, facts) = (&view.open.node, &view.cooked.facts);
    heading(ui, "What this is");
    let text = RichText::new(node_text::what_this_is(node, facts)).size(13.5);
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(theme::LG);
    if matches!(node, NodeRef::Other { .. }) {
        super::node_lists::members(ui, view, actions);
        return;
    }
    heading(ui, "Facts");
    for row in rows(node, facts, view.net.history.now()) {
        fact_row(ui, &row);
    }
    if let Some(top) = view.cooked.alerts.iter().map(|alert| alert.severity).max() {
        ui.add_space(theme::LG);
        if alerts_line(ui, view.cooked.alerts.len(), top).clicked() {
            actions.push(NodeAction::Tab(NodeTab::Alerts));
        }
    }
}

/// Width of the label column of the facts grid.
const LABEL_W: f32 = 112.0;

/// One `label  value  note` row, 22 high with a hairline under it. A value that
/// does not fit is cut with an ellipsis and shown whole in a tooltip.
fn fact_row(ui: &mut Ui, row: &Row) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let muted = theme::muted(ui);
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        row.label,
        FontId::proportional(12.5),
        muted,
    );
    let mut job = LayoutJob::default();
    let ink = ui.visuals().text_color();
    job.append(&row.value, 0.0, text_format(13.0, ink));
    if let Some(note) = row.note {
        job.append(&format!("  {note}"), 0.0, text_format(12.0, muted));
    }
    job.wrap = TextWrapping::truncate_at_width((rect.width() - LABEL_W).max(40.0));
    let galley = ui.painter().layout_job(job);
    let cut = galley.elided;
    let at = pos2(
        rect.left() + LABEL_W,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, ink);
    let line = theme::card_stroke(ui).color;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, line.gamma_multiply(0.7)),
    );
    if cut {
        let note = row.note.map_or(String::new(), |n| format!(" ({n})"));
        response.on_hover_text(format!("{}{note}", row.value));
    }
}

fn text_format(size: f32, color: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::proportional(size),
        color,
        ..TextFormat::default()
    }
}

/// A strip in the tone of the highest severity: "2 Watch alerts   Open >".
fn alerts_line(ui: &mut Ui, count: usize, top: crate::watch::Severity) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let tone = theme::tone(ui, top.tone());
    let fill = theme::tone_bg(ui, top.tone());
    let edge = tone.gamma_multiply(if response.hovered() { 0.9 } else { 0.4 });
    ui.painter().rect(
        rect,
        theme::RADIUS_LG,
        fill,
        egui::Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Inside,
    );
    let at =
        egui::Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(16.0, 16.0));
    icons::paint(ui.painter(), Glyph::Tab(TabGlyph::Alert), at, tone);
    let noun = if count == 1 { "alert" } else { "alerts" };
    let text = format!("{count} Watch {noun} about this");
    ui.painter().text(
        pos2(rect.left() + 38.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        tone,
    );
    ui.painter().text(
        pos2(rect.right() - 14.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        "Open \u{203a}",
        FontId::proportional(12.5),
        tone,
    );
    widgets::pointer(response)
}
