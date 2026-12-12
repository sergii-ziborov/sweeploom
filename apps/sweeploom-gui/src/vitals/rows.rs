//! The shared table of processes or sessions inside the modals. A click, or Enter on the row that
//! Up/Down selected, opens the Inspector over the modal.

use eframe::egui::{self, Align, Layout, RichText};
use egui_extras::Column;

use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::theme::{self, Tone};
use crate::widgets::{self, TABLE_ROW, fit};

/// One table row.
pub(super) struct AppRow {
    /// What the Inspector opens; `None` rows are not clickable.
    pub subject: Option<Subject>,
    /// Name.
    pub title: String,
    /// The cells after the name, in column order.
    pub cells: Vec<String>,
    /// Tone of the last cell (growth, verdict).
    pub tone: Tone,
    /// Points of a small chart drawn in the spark column.
    pub spark: Vec<f32>,
    /// Hover text of the row.
    pub hover: String,
}

/// A column after the name: header and width.
pub(super) type Col = (&'static str, f32);

/// Width of the spark column, when rows carry sparks.
const SPARK_W: f32 = 64.0;

/// Draw `rows` as the trailing block. A clicked (or Enter) row with a subject opens the Inspector
/// over the modal; the picked index is returned either way.
pub(super) fn app_table(
    app: &mut SweepLoomApp,
    ui: &mut egui::Ui,
    id: &str,
    cols: &[Col],
    rows: &[AppRow],
    tab: InspectTab,
) -> Option<usize> {
    let view = &mut app.vitals.view;
    view.rows = rows.len();
    if view.selected.is_none()
        && let Some(want) = view.focus_subject
    {
        view.selected = rows.iter().position(|r| r.subject == Some(want));
        view.scroll = view.selected;
    }
    let selected = view.selected;
    let scroll = view.scroll.take();
    let enter = std::mem::take(&mut view.enter);
    let sparks = rows.iter().any(|r| !r.spark.is_empty());
    let mut picked = None;
    trailing(ui, |ui, body| {
        let mut table = widgets::table(ui, id)
            .striped(false)
            .sense(egui::Sense::click())
            .min_scrolled_height(body)
            .max_scroll_height(body)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(120.0).clip(true));
        if let Some(row) = scroll {
            table = table.scroll_to_row(row, Some(Align::Center));
        }
        for (_, width) in cols {
            table = table.column(Column::exact(*width).clip(true));
        }
        if sparks {
            table = table.column(Column::exact(SPARK_W));
        }
        table
            .header(TABLE_ROW, |mut head| {
                head.col(|ui| header(ui, "Name"));
                for (name, _) in cols {
                    head.col(|ui| header(ui, name));
                }
                if sparks {
                    head.col(|ui| header(ui, "Last 60 s"));
                }
            })
            .body(|body| {
                body.rows(TABLE_ROW, rows.len(), |mut row| {
                    let index = row.index();
                    let Some(item) = rows.get(index) else {
                        return;
                    };
                    row.set_selected(selected == Some(index));
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&item.title).strong()).truncate());
                    });
                    let last = item.cells.len().saturating_sub(1);
                    for (i, cell) in item.cells.iter().enumerate() {
                        row.col(|ui| {
                            let mut text = RichText::new(cell).size(13.0);
                            if i == last && item.tone != Tone::Neutral {
                                text = text.color(theme::tone(ui, item.tone));
                            }
                            ui.add(egui::Label::new(text).truncate());
                        });
                    }
                    if sparks {
                        row.col(|ui| {
                            let max = item.spark.iter().copied().fold(1.0_f32, f32::max);
                            widgets::sparkline_max(
                                ui,
                                &item.spark,
                                egui::vec2(SPARK_W - 6.0, 18.0),
                                theme::series(ui, 0),
                                Some(max),
                            );
                        });
                    }
                    let response = row.response();
                    let response = if item.hover.is_empty() {
                        response
                    } else {
                        response.on_hover_text(&item.hover)
                    };
                    if response.clicked() || (enter && selected == Some(index)) {
                        picked = Some(index);
                    }
                });
            });
    });
    let index = picked?;
    app.vitals.view.selected = Some(index);
    if let Some(subject) = rows.get(index).and_then(|r| r.subject) {
        app.inspect.open_over(subject, tab, None);
    }
    Some(index)
}

fn header(ui: &mut egui::Ui, name: &str) {
    ui.label(RichText::new(name).size(12.0).color(theme::muted(ui)));
}

/// The trailing block: `fit::trailing` when the room allows its minimum, else exactly the room
/// that is left, so a short table at the smallest window still fits and scrolls inside itself.
pub(super) fn trailing<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui, f32) -> R) -> R {
    let room = ui.available_height();
    if room >= fit::TABLE_MIN + fit::TABLE_HEAD {
        return fit::trailing(ui, 0.0, add);
    }
    let height = room.max(fit::TABLE_HEAD + TABLE_ROW);
    let size = egui::vec2(ui.available_width(), height);
    let out = ui
        .allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(height);
            ui.set_max_height(height);
            add(ui, height - fit::TABLE_HEAD)
        })
        .inner;
    fit::mark_trailing(ui.ctx(), height);
    out
}
