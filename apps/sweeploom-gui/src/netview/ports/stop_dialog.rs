//! The confirmation before a process is stopped: an `egui::Modal` in the same
//! look as the disk confirmations (card surface, header, hairlines).

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, UiBuilder, pos2, vec2,
};

use crate::icons::{self, Glyph, TabGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

const WIDTH: f32 = 520.0;
const HEADER: f32 = 64.0;

/// What the dialog says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Info {
    /// Image name.
    pub name: String,
    pub pid: u32,
    /// Every port the process holds open, one line each.
    pub ports: Vec<String>,
    /// The platform can ask politely instead of ending the process.
    pub polite: bool,
}

/// What the user chose.
pub(super) enum Outcome {
    Open,
    Confirm,
    Cancel,
}

impl Info {
    pub(super) fn title(&self) -> String {
        format!("Stop {}?", self.name)
    }

    pub(super) fn summary(&self) -> String {
        let count = self.ports.len();
        let ports = if count == 1 { "port" } else { "ports" };
        format!("pid {} \u{00b7} holds {count} open {ports}", self.pid)
    }

    pub(super) fn explainer(&self) -> &'static str {
        if self.polite {
            "SweepLoom asks the process to stop (SIGTERM). Most programs save and exit; one that ignores the request keeps running. Anything connected to its ports is cut off."
        } else {
            "Windows has no polite stop, so the process ends at once and unsaved work in it is lost. Anything connected to its ports is cut off."
        }
    }

    pub(super) fn confirm(&self) -> &'static str {
        if self.polite {
            "Ask it to stop"
        } else {
            "Stop process"
        }
    }
}

/// Draw the modal. Esc and a click outside cancel.
pub(super) fn show(ctx: &egui::Context, info: &Info) -> Outcome {
    let mut outcome = Outcome::Open;
    let modal = egui::Modal::new(egui::Id::new("ports-stop-confirmation"))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                if header(ui, info) {
                    outcome = Outcome::Cancel;
                }
                body(ui, info);
                rule(ui);
                match footer(ui, info) {
                    Outcome::Open => {}
                    other => outcome = other,
                }
            });
        });
    if modal.should_close() {
        outcome = Outcome::Cancel;
    }
    outcome
}

fn rule(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, theme::card_stroke(ui).color);
}

/// Icon, title and summary on the left, close on the right. True when closed.
fn header(ui: &mut egui::Ui, info: &Info) -> bool {
    let (top, _) = ui.allocate_exact_size(vec2(WIDTH, HEADER), Sense::hover());
    let inner = top.shrink2(vec2(20.0, 0.0));
    let mut end = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let closed = crate::inspect::close_button(&mut end).clicked();
    let mid = top.center().y;
    let badge = Rect::from_center_size(pos2(inner.left() + 16.0, mid), vec2(32.0, 32.0));
    ui.painter()
        .rect_filled(badge, CornerRadius::same(8), theme::tone_bg(ui, Tone::Warn));
    icons::paint(
        ui.painter(),
        Glyph::Tab(TabGlyph::Alert),
        badge.shrink(7.0),
        theme::tone(ui, Tone::Warn),
    );
    let text = Rect::from_min_max(
        pos2(inner.left() + 44.0, mid - 24.0),
        pos2(inner.right() - 36.0, mid + 24.0),
    );
    let mut column = ui.new_child(
        UiBuilder::new()
            .max_rect(text)
            .layout(Layout::top_down(Align::Min)),
    );
    column.spacing_mut().item_spacing.y = 3.0;
    column.add(
        egui::Label::new(RichText::new(info.title()).size(18.0).strong())
            .truncate()
            .selectable(false),
    );
    let muted = theme::muted(&column);
    column.add(
        egui::Label::new(RichText::new(info.summary()).size(12.5).color(muted))
            .truncate()
            .selectable(false),
    );
    crate::inspect::hairline(ui, top);
    closed
}

fn body(ui: &mut egui::Ui, info: &Info) {
    Frame::new()
        .inner_margin(Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(WIDTH - 40.0);
            ui.add(egui::Label::new(RichText::new(info.explainer()).size(13.5)).wrap());
            ui.add_space(theme::MD);
            ui.label(
                RichText::new("Ports that close")
                    .size(12.5)
                    .color(theme::muted(ui)),
            );
            ui.add_space(theme::XS);
            Frame::new()
                .fill(theme::inset(ui))
                .stroke(theme::card_stroke(ui))
                .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 40.0 - 24.0 - 2.0);
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for line in &info.ports {
                                ui.add(egui::Label::new(line).truncate().selectable(false));
                            }
                        });
                });
        });
}

/// Cancel and the destructive button, right-aligned.
fn footer(ui: &mut egui::Ui, info: &Info) -> Outcome {
    let mut outcome = Outcome::Open;
    Frame::new()
        .inner_margin(Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SM;
            let size = vec2(WIDTH - 40.0, 30.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                if widgets::apply_button(ui, info.confirm()).clicked() {
                    outcome = Outcome::Confirm;
                }
                if widgets::button(ui, "Cancel", true).clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(ports: usize, polite: bool) -> Info {
        Info {
            name: "node.exe".to_owned(),
            pid: 4242,
            ports: (0..ports).map(|n| format!("TCP {}", 3000 + n)).collect(),
            polite,
        }
    }

    #[test]
    fn the_dialog_names_the_process_and_counts_the_ports() {
        assert_eq!(info(1, false).title(), "Stop node.exe?");
        assert_eq!(
            info(1, false).summary(),
            "pid 4242 \u{00b7} holds 1 open port"
        );
        assert_eq!(
            info(3, false).summary(),
            "pid 4242 \u{00b7} holds 3 open ports"
        );
    }

    #[test]
    fn the_wording_follows_what_the_platform_can_do() {
        assert!(
            info(1, false)
                .explainer()
                .contains("Windows has no polite stop")
        );
        assert_eq!(info(1, false).confirm(), "Stop process");
        assert!(info(1, true).explainer().contains("SIGTERM"));
        assert_eq!(info(1, true).confirm(), "Ask it to stop");
    }
}
