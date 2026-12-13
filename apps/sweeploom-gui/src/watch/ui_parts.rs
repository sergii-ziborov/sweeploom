//! Small pieces the Watch screens share: dots, ages, chips and headings.

use std::time::SystemTime;

use eframe::egui::{self, Color32, Painter, Pos2, RichText, Sense, Stroke, vec2};

use super::types::{Alert, AlertState, Severity};
use crate::theme::{self, Tone};
use crate::widgets;

/// Word for a severity.
pub(super) fn sev_label(severity: Severity) -> &'static str {
    match severity {
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
        Severity::Info => "Info",
    }
}

/// Where an alert is in its life, in a word.
pub(super) fn state_label(alert: &Alert) -> &'static str {
    match alert.state {
        AlertState::New => "New",
        AlertState::Seen => "Seen",
        AlertState::Dismissed { .. } => "Dismissed",
    }
}

/// A filled 8 px dot; a New alert gets a thin accent ring around it.
pub(super) fn dot(painter: &Painter, center: Pos2, color: Color32, ring: bool) {
    painter.circle_filled(center, 4.0, color);
    if ring {
        painter.circle_stroke(center, 6.5, Stroke::new(1.5_f32, theme::accent()));
    }
}

/// "now", "2m", "3h" or "4d": how long ago `at` was.
pub(super) fn age(now: SystemTime, at: SystemTime) -> String {
    let secs = now.duration_since(at).map_or(0, |gap| gap.as_secs());
    match secs {
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

/// A small heading over a block of the detail pane.
pub(super) fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(theme::MD);
    ui.label(
        RichText::new(text)
            .size(12.5)
            .strong()
            .color(theme::muted(ui)),
    );
    ui.add_space(2.0);
}

/// A card of exactly `size`. `add` gets the room inside it.
pub(super) fn panel(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    add: impl FnOnce(&mut egui::Ui, egui::Vec2),
) {
    let inner = vec2((size.x - 30.0).max(40.0), (size.y - 30.0).max(40.0));
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        widgets::card_frame(ui)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                add(ui, inner);
            });
    });
}

/// A rule id as a quiet chip.
pub(super) fn id_chip(ui: &mut egui::Ui, id: &str) -> egui::Response {
    widgets::chip(ui, id, theme::inset(ui), theme::muted(ui))
}

/// "N alerts" chip for the Inspector header: 24 px, tinted by the highest
/// severity, clickable.
pub(crate) fn alert_chip(ui: &mut egui::Ui, text: &str, tone: Tone) -> egui::Response {
    let color = theme::tone(ui, tone);
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.5), color);
    let size = vec2(galley.size().x + 20.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.painter()
        .rect_filled(rect, 12.0, theme::tone_bg(ui, tone));
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            12.0,
            Stroke::new(1.0_f32, color),
            egui::StrokeKind::Inside,
        );
    }
    let at = egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color);
    widgets::pointer(response)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn ages_are_short_words() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ago = |secs| age(now, now - Duration::from_secs(secs));
        assert_eq!(ago(5), "now");
        assert_eq!(ago(120), "2m");
        assert_eq!(ago(7200), "2h");
        assert_eq!(ago(3 * 86_400), "3d");
        assert_eq!(age(now, now + Duration::from_secs(9)), "now");
    }
}
