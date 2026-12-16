//! The facts table every modal shares: label, value and what it means in one plain line. A row with
//! an empty value and no help is a group heading.

use eframe::egui::{self, Align, Layout, RichText};
use egui_extras::Column;

use crate::theme::{self, Tone};
use crate::widgets::{self, TABLE_ROW};
/// One row of a facts table. A row with an empty `value` is a group heading.
pub(super) struct Fact {
    pub label: String,
    pub value: String,
    pub help: std::borrow::Cow<'static, str>,
    pub tone: Tone,
}

/// A fact with neutral tone.
pub(super) fn fact(label: impl Into<String>, value: impl Into<String>, help: &'static str) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
        help: help.into(),
        tone: Tone::Neutral,
    }
}

/// A fact whose explanation is made at run time (a driver problem, a reset count).
pub(super) fn fact_text(
    label: impl Into<String>,
    value: impl Into<String>,
    help: String,
    tone: Tone,
) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
        help: help.into(),
        tone,
    }
}

/// A group heading inside a facts table.
pub(super) fn group(label: &str) -> Fact {
    fact(label, "", "")
}

/// Label, value and what it means, as the trailing block (it scrolls inside itself).
pub(super) fn facts(ui: &mut egui::Ui, id: &str, rows: &[Fact]) {
    super::rows::trailing(ui, |ui, body| {
        let label_w = (ui.available_width() * 0.3).clamp(150.0, 260.0);
        widgets::table(ui, id)
            .striped(true)
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(label_w).clip(true))
            .column(Column::exact(150.0).clip(true))
            .column(Column::remainder().clip(true))
            .header(TABLE_ROW, |mut head| {
                for name in ["What", "Now", "What it means"] {
                    head.col(|ui| {
                        ui.label(RichText::new(name).size(12.0).color(theme::muted(ui)));
                    });
                }
            })
            .body(|body| {
                body.rows(TABLE_ROW, rows.len(), |mut row| {
                    let Some(item) = rows.get(row.index()) else {
                        return;
                    };
                    if item.value.is_empty() && item.help.is_empty() {
                        row.col(|ui| {
                            ui.label(RichText::new(&item.label).size(12.5).strong());
                        });
                        row.col(|_| {});
                        row.col(|_| {});
                        return;
                    }
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&item.label).size(13.0)).truncate());
                    });
                    row.col(|ui| {
                        let color = if item.tone == Tone::Neutral {
                            ui.visuals().strong_text_color()
                        } else {
                            theme::tone(ui, item.tone)
                        };
                        ui.add(
                            egui::Label::new(RichText::new(&item.value).size(13.0).color(color))
                                .truncate(),
                        );
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(item.help.as_ref())
                                    .size(12.0)
                                    .color(theme::muted(ui)),
                            )
                            .truncate(),
                        )
                        .on_hover_text(item.help.as_ref());
                    });
                });
            });
    });
}
