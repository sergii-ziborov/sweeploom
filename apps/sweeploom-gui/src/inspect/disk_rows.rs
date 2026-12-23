//! The open-files list: folder rows that expand, file rows with an access pill
//! and Copy / Show actions on hover and in the context menu.

use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2};

use super::Action;
use super::disk_tree::{self, Folder, Line, Row};
use super::parts::reveal_label;
use crate::icons::{self, Glyph, TabGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

const ROW_HEIGHT: f32 = 40.0;
const ACCESS_TIP: &str = "Access the file was opened with; not live activity.";
const OBSERVATION_TIP: &str = "Completed open-handle polls in which this path was present. This is not live I/O, a read count, or total file usage.";

/// The scrolling list, `height` tall. Rows beyond the viewport are not drawn.
pub(super) fn list(
    ui: &mut egui::Ui,
    lines: &[Line<'_>],
    height: f32,
    salt: impl std::hash::Hash,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, lines.len(), |ui, range| {
            for line in &lines[range] {
                match line {
                    Line::Folder(folder, open) => folder_row(ui, folder, *open, actions),
                    Line::File(row) => file_row(ui, row, actions),
                }
            }
        });
}

/// Draw `right` first from the right edge, then `left` in what remains.
fn split_row(
    ui: &mut egui::Ui,
    rect: Rect,
    left: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui),
) {
    let mut end = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    right(&mut end);
    let edge = (end.min_rect().left() - theme::SM).max(rect.left());
    let mut start = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(rect.min, pos2(edge, rect.bottom())))
            .layout(Layout::left_to_right(Align::Center)),
    );
    left(&mut start);
}

fn row_frame(ui: &mut egui::Ui) -> (Rect, egui::Response) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if response.contains_pointer() {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    (rect.shrink2(vec2(6.0, 0.0)), response)
}

fn folder_row(ui: &mut egui::Ui, folder: &Folder, open: bool, actions: &mut Vec<Action>) {
    let (rect, response) = row_frame(ui);
    let expandable = !folder.rows.is_empty();
    let mut toggled = expandable && response.clicked();
    split_row(
        ui,
        rect,
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SM;
            if expandable {
                toggled |= widgets::disclose(ui, open, theme::muted(ui));
            } else {
                ui.add_space(24.0);
            }
            ui.add(
                egui::Label::new(RichText::new(&folder.label).size(13.0))
                    .truncate()
                    .selectable(false),
            );
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SM;
            let writers = folder.writers();
            if writers > 0 {
                widgets::pill(ui, &format!("{writers} open for write"), Tone::Caution);
            }
            let files = disk_tree::files_chip(folder.rows.len());
            if !files.is_empty() {
                widgets::pill(ui, &files, Tone::Muted);
            }
            if folder.held {
                widgets::pill(ui, "held open", Tone::Muted);
            }
        },
    );
    if toggled {
        actions.push(Action::ToggleFolder(folder.path.clone()));
    }
    folder_menu(&response, folder, actions);
}

fn folder_menu(response: &egui::Response, folder: &Folder, actions: &mut Vec<Action>) {
    response.context_menu(|ui| {
        if ui.button("Copy path").clicked() {
            actions.push(Action::Copy(crate::format::short_path(&folder.path)));
            ui.close();
        }
        if ui.button(reveal_label()).clicked() {
            actions.push(Action::OpenPath(folder.path.clone()));
            ui.close();
        }
    });
}

fn file_row(ui: &mut egui::Ui, row: &Row, actions: &mut Vec<Action>) {
    let (rect, response) = row_frame(ui);
    let hovered = response.contains_pointer();
    split_row(
        ui,
        rect,
        |ui| {
            ui.add_space(32.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(
                    egui::Label::new(RichText::new(&row.name).size(13.0))
                        .truncate()
                        .selectable(false),
                );
                let (seen, total) = row.observation;
                let observed = if total == 0 {
                    "waiting for the first completed refresh".to_owned()
                } else {
                    format!("seen {seen}/{total} refreshes")
                };
                ui.add(
                    egui::Label::new(RichText::new(observed).size(10.5).color(theme::muted(ui)))
                        .truncate()
                        .selectable(false),
                )
                .on_hover_text(OBSERVATION_TIP);
            });
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (mut copy, mut show) = (false, false);
            if hovered {
                show = icon_button(ui, TabGlyph::FolderOpen, &reveal_label());
                copy = icon_button(ui, TabGlyph::Copy, "Copy path");
            } else {
                ui.add_space(52.0);
            }
            access_pill(ui, row);
            if let Some(owner) = &row.owner {
                widgets::pill(ui, owner, Tone::Muted);
            }
            if copy {
                actions.push(Action::Copy(crate::format::short_path(&row.path)));
            }
            if show {
                actions.push(Action::OpenPath(row.path.clone()));
            }
        },
    );
    response.clone().on_hover_text(format!(
        "{}\n{OBSERVATION_TIP}",
        crate::format::short_path(&row.path)
    ));
    response.context_menu(|ui| {
        if ui.button("Copy path").clicked() {
            actions.push(Action::Copy(crate::format::short_path(&row.path)));
            ui.close();
        }
        if ui.button(reveal_label()).clicked() {
            actions.push(Action::OpenPath(row.path.clone()));
            ui.close();
        }
    });
}

fn access_pill(ui: &mut egui::Ui, row: &Row) {
    let (text, tone) = match (row.read, row.write) {
        (true, true) => ("read+write", Tone::Caution),
        (_, true) => ("write", Tone::Caution),
        _ => ("read", Tone::Info),
    };
    widgets::pill(ui, text, tone).on_hover_text(ACCESS_TIP);
}

/// A 22 px icon button with a tooltip. True when clicked.
fn icon_button(ui: &mut egui::Ui, glyph: TabGlyph, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        theme::muted(ui)
    };
    if response.hovered() {
        ui.painter().rect_filled(rect, 4.0, theme::inset(ui));
    }
    icons::paint(
        ui.painter(),
        Glyph::Tab(glyph),
        Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
        color,
    );
    widgets::pointer(response).on_hover_text(tip).clicked()
}
