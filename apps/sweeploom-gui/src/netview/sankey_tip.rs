//! The map's hover tooltip: what is under the pointer, and what a click does.

use eframe::egui::{self, RichText, Ui};

use super::domain;
use super::fmt;
use super::sankey_click::{Click, click_of};
use super::sankey_draw::app_label;
use super::sankey_paint::{Hit, Scene};
use crate::format::format_bytes;
use crate::theme;
use crate::watch::Mark;

/// Tooltip text of a hover target.
#[must_use]
pub(crate) fn tooltip(scene: &Scene, hit: Hit, window: &str) -> String {
    let m = &scene.model;
    let (head, count, bytes, extra) = match hit {
        Hit::Node(at) => {
            let node = &m.nodes[at];
            let name = if node.col == 0 {
                app_label(node)
            } else {
                node.label.clone()
            };
            let extra = node
                .source
                .map(|source| format!(" \u{00b7} name from {}", domain::source_label(source)))
                .unwrap_or_default();
            (name, node.count, node.bytes, extra)
        }
        Hit::Band(at) => {
            let link = &m.links[at];
            let app = &m.nodes[link.app].label;
            let (from, to) = (&m.nodes[link.from], &m.nodes[link.to]);
            let route = if from.col == 0 {
                format!("{} \u{203a} {}", from.label, to.label)
            } else {
                format!("{app} \u{203a} {} \u{203a} {}", from.label, to.label)
            };
            let extra = to
                .source
                .map(|source| format!(" \u{00b7} name from {}", domain::source_label(source)))
                .unwrap_or_default();
            (route, link.count, link.bytes, extra)
        }
    };
    let noun = if count == 1 {
        "connection"
    } else {
        "connections"
    };
    let mut text = format!(
        "{head} \u{00b7} {count} {noun} ({})",
        fmt::percent(f64::from(count), f64::from(m.total_count))
    );
    if scene.bytes {
        text.push_str(&format!(
            " \u{00b7} {} ({})",
            format_bytes(bytes),
            fmt::percent(bytes as f64, m.total_bytes as f64)
        ));
    }
    format!("{text} \u{00b7} {window}{extra}")
}

/// The last tooltip line: what a click on `hit` does.
#[must_use]
pub(crate) fn hint(scene: &Scene, hit: Hit) -> &'static str {
    let modifier = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    match click_of(scene, hit, false) {
        Some(Click::Node(super::node::NodeRef::Link { .. })) => {
            if modifier == "Cmd" {
                "Click for details \u{00b7} Cmd+click to show in Flows"
            } else {
                "Click for details \u{00b7} Ctrl+click to show in Flows"
            }
        }
        Some(Click::Node(super::node::NodeRef::App { .. })) if !crate::edition::STORE => {
            if modifier == "Cmd" {
                "Click for details \u{00b7} Cmd+click to inspect"
            } else {
                "Click for details \u{00b7} Ctrl+click to inspect"
            }
        }
        _ => "Click for details",
    }
}

/// Show the tooltip: the text, the Watch line when there are alerts, and the hint.
pub(crate) fn show(
    response: &egui::Response,
    scene: &Scene,
    hit: Hit,
    window: &str,
    alerts: Option<Mark>,
) {
    let text = tooltip(scene, hit, window);
    let hint = hint(scene, hit);
    response.clone().on_hover_ui_at_pointer(|ui: &mut Ui| {
        ui.label(text);
        if let Some(mark) = alerts {
            let tone = theme::tone(ui, mark.severity.tone());
            let noun = if mark.count == 1 { "alert" } else { "alerts" };
            ui.label(RichText::new(format!("{} Watch {noun}", mark.count)).color(tone));
        }
        ui.label(RichText::new(hint).size(12.0).color(theme::muted(ui)));
    });
}
