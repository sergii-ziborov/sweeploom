//! Parts of the alert detail about where a process came from: the agent
//! session chip and actor chain, the known-app poll note, and command lines as
//! monospace blocks that scroll inside themselves.

use eframe::egui::{self, Align, Layout, RichText, Sense, Stroke};

use super::origin::{Link, Origin};
use super::types::{Alert, ProcessCard};
use super::ui_detail::Env;
use super::ui_parts::heading;
use super::ui_state::Act;
use crate::theme::{self, Tone};
use crate::widgets;

/// Tallest a command block grows before it scrolls inside itself.
const CODE_H: f32 = 120.0;
/// Same for a decoded `-EncodedCommand`.
const DECODED_H: f32 = 150.0;
/// Indent per link of the chain.
const STEP: f32 = 14.0;

/// A tinted, wrapping pill; clickable when `click` is set.
fn chip(ui: &mut egui::Ui, text: &str, tone: Tone, click: bool) -> egui::Response {
    let color = theme::tone(ui, tone);
    let frame = egui::Frame::new()
        .fill(theme::tone_bg(ui, tone))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            let text = RichText::new(text).size(12.5).color(color);
            ui.add(egui::Label::new(text).wrap().selectable(false));
        });
    let sense = if click {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(frame.response.rect, ui.id().with("origin-chip"), sense);
    if click && response.hovered() {
        let stroke = Stroke::new(1.0_f32, color);
        let rect = frame.response.rect;
        ui.painter()
            .rect_stroke(rect, 12.0, stroke, egui::StrokeKind::Inside);
    }
    if click {
        widgets::pointer(response)
    } else {
        response
    }
}

fn link_line(link: &Link) -> String {
    let mut parts = vec![format!("pid {}", link.pid), link.trust.label().to_owned()];
    if let Some(publisher) = link.publisher.as_deref().filter(|p| !p.is_empty()) {
        parts.push(format!("by {publisher}"));
    }
    if !link.alive {
        parts.push("exited".to_owned());
    }
    parts.join(" \u{b7} ")
}

/// The chain from the session down to the actor, one indented line each.
fn chain(ui: &mut egui::Ui, origin: &Origin) {
    ui.spacing_mut().item_spacing.y = 3.0;
    for (depth, link) in origin.chain.iter().rev().enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space((depth as f32).min(6.0) * STEP);
            if depth > 0 {
                // A painted elbow: the UI font has no box-drawing glyphs.
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), Sense::hover());
                let stroke = Stroke::new(1.0_f32, theme::muted(ui));
                let corner = egui::pos2(rect.left() + 2.0, rect.center().y);
                let painter = ui.painter();
                painter.line_segment([egui::pos2(corner.x, rect.top()), corner], stroke);
                painter.line_segment([corner, egui::pos2(rect.right(), corner.y)], stroke);
            }
            let tone = if link.trust.warns() {
                Tone::Caution
            } else {
                Tone::Muted
            };
            ui.vertical(|ui| {
                let name = RichText::new(&link.name).size(12.5).strong();
                ui.add(egui::Label::new(name).wrap());
                let detail = RichText::new(link_line(link))
                    .size(12.0)
                    .color(theme::tone(ui, tone));
                ui.add(egui::Label::new(detail).wrap());
            });
        });
    }
}

/// "Who started it": the session chip, what the chain means, and the chain.
pub(super) fn origin(ui: &mut egui::Ui, alert: &Alert, env: &Env, act: &mut Option<Act>) {
    let Some(origin) = &alert.origin else {
        return;
    };
    heading(ui, "Who started it");
    let tone = if origin.trusted {
        Tone::Info
    } else {
        Tone::Caution
    };
    let text = origin.chip(env.home);
    let named = !origin.tool.is_empty();
    let response = chip(ui, &text, tone, named && env.session.is_some());
    match env.session {
        Some(id) if named => {
            if response
                .on_hover_text("Open this session in the Inspector")
                .clicked()
            {
                *act = Some(Act::Session(id));
            }
        }
        _ if named => {
            response.on_hover_text("The session is no longer running");
        }
        _ => {}
    }
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(origin.verdict()).size(12.5)).wrap());
    ui.add_space(6.0);
    chain(ui, origin);
}

/// Why a known app's rhythm is Low and grouped.
pub(super) fn poll_note(ui: &mut egui::Ui, alert: &Alert) {
    if !alert.poll {
        return;
    }
    heading(ui, "Known app update/poll");
    let text = format!(
        "{} is a known app with a valid signature, in its usual folder. Apps like it \
         check for updates or sync on a steady rhythm, so this is listed as Low and \
         grouped with other known apps' polls. It fires at its usual level again if the \
         program moves or loses its signature.",
        alert.actor.name
    );
    ui.add(egui::Label::new(RichText::new(text).size(12.5)).wrap());
}

/// A labelled monospace block with a Copy button. Long text wraps and
/// scrolls inside the block, never past the pane's edges.
fn code(ui: &mut egui::Ui, salt: &str, label: &str, text: &str, max_h: f32) -> bool {
    let mut copy = false;
    ui.add_space(theme::SM);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(theme::muted(ui)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = egui::Button::new(RichText::new("Copy").size(12.0)).small();
            copy = widgets::pointer(ui.add(button))
                .on_hover_text("Copy the whole text")
                .clicked();
        });
    });
    egui::Frame::new()
        .fill(theme::inset(ui))
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(("watch-code", salt))
                .max_height(max_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let text = RichText::new(text).monospace().size(12.0);
                    ui.add(egui::Label::new(text).wrap());
                });
        });
    copy
}

/// A decoded `-EncodedCommand` (the readable part, so first), the command
/// line and the parent's.
pub(super) fn commands(ui: &mut egui::Ui, card: &ProcessCard, act: &mut Option<Act>) {
    let blocks = [
        (
            "decoded",
            "Decoded -EncodedCommand (shown as text, never run)",
            card.decoded.as_deref(),
            DECODED_H,
        ),
        ("cmd", "Command line", Some(card.command.as_str()), CODE_H),
        (
            "parent",
            "Parent's command line",
            card.parent.as_ref().map(|(_, _, command)| command.as_str()),
            CODE_H,
        ),
    ];
    for (salt, label, text, max_h) in blocks {
        let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        if code(ui, salt, label, text, max_h) {
            *act = Some(Act::Copy(text.to_owned()));
        }
    }
}
