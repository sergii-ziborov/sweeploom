//! The ghost row: shown above a table when the selected thing did not exist
//! at the shown moment. 28 px plus a 4-px gap, so it shortens the table and
//! never the page.

use std::time::SystemTime;

use eframe::egui::{self, Pos2, RichText, Sense, Shape, Stroke};
use sweeploom_rewind::{Presence, Subject};

use super::{clock, presence, shown_at};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets;

/// Height of the row.
const HEIGHT: f32 = 28.0;
/// Gap below the row.
const GAP: f32 = 4.0;

/// What the user did on a ghost row.
pub(crate) enum GhostAct {
    /// Jump to this time: when the subject started, or when it was last seen.
    Jump(SystemTime),
}

/// The sentence for `subject` at the shown time `shown`: when it was absent
/// and when it started or ended.
pub(super) fn sentence(
    name: &str,
    subject: &Subject,
    presence: Presence,
    shown: SystemTime,
) -> Option<(String, SystemTime)> {
    let listener = matches!(subject, Subject::Flow(flow) if flow.remote.is_none());
    let (absent, began, ended) = match subject {
        Subject::Flow(_) if listener => ("not listening", "opened", "closed"),
        Subject::Flow(_) => ("not open", "opened", "closed"),
        Subject::Process(_) | Subject::Session(_) => ("not running", "started", "exited"),
        Subject::Alert(_) | Subject::None => return None,
    };
    let at = clock::hms(shown);
    match presence {
        Presence::NotYet { from } => Some((
            format!(
                "{name} \u{b7} {absent} at {at} \u{b7} {began} {}",
                clock::hms(from)
            ),
            from,
        )),
        Presence::Gone { at: last } => Some((
            format!(
                "{name} \u{b7} {absent} at {at} \u{b7} {ended} {}",
                clock::hms(last)
            ),
            last,
        )),
        Presence::Present | Presence::Unknown => None,
    }
}

/// Draw the row for `subject`, named `name`, when it was absent at the shown
/// moment. Nothing while live or when the subject was there.
pub(crate) fn ghost_row(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    subject: &Subject,
    name: &str,
) -> Option<GhostAct> {
    let shown = shown_at(app)?;
    let (text, target) = sentence(name, subject, presence(app, subject), shown)?;
    // The parent adds its item spacing after the block: take it out of the
    // gap, so the row and its gap are exactly 28 + 4 px.
    let gap = (GAP - ui.spacing().item_spacing.y).max(0.0);
    let (block, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), HEIGHT + gap),
        Sense::hover(),
    );
    let rect = egui::Rect::from_min_size(block.min, egui::vec2(block.width(), HEIGHT));
    ui.painter()
        .rect_filled(rect, theme::RADIUS_SM, theme::inset(ui));
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    let stroke = theme::card_stroke(ui);
    ui.painter().extend(Shape::dashed_line(
        &corners,
        Stroke::new(1.0_f32, stroke.color),
        4.0,
        3.0,
    ));
    let jump = format!("Jump to {}", clock::hms(target));
    let button = ui
        .painter()
        .layout_no_wrap(
            jump.clone(),
            egui::FontId::proportional(12.5),
            theme::muted(ui),
        )
        .size()
        .x
        + 20.0;
    let chip = egui::Rect::from_center_size(
        Pos2::new(rect.right() - 6.0 - button / 2.0, rect.center().y),
        egui::vec2(button, 24.0),
    );
    let mut act = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(chip)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            if widgets::link_chip(ui, &jump).clicked() {
                act = Some(GhostAct::Jump(target));
            }
        },
    );
    let label = egui::Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top()),
        Pos2::new(chip.left() - 8.0, rect.bottom()),
    );
    let centered = egui::Layout::left_to_right(egui::Align::Center);
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(label).layout(centered),
        |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&text)
                        .italics()
                        .size(12.5)
                        .color(theme::muted(ui)),
                )
                .truncate(),
            )
            .on_hover_text(&text);
        },
    );
    act
}
