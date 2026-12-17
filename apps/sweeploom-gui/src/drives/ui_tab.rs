//! Vault › Drive Sync: the page, its toolbar and the drive list (B.7).

use std::time::Instant;

use eframe::egui::{self, Align, Align2, Layout, RichText, Sense, vec2};

use super::flow::Toast;
use super::{DriveRow, RowState, ui_drive, ui_jobs};
use crate::app::SweepLoomApp;
use crate::icons::{self, Glyph, VaultGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

use super::ui_state::dialogs;
pub(super) use super::ui_state::{Act, Dialog, Flow, UiState, View, VolumeList, open_add, view};

/// Width of the drive list.
const LIST_W: f32 = 220.0;
/// Height of one drive in the list.
const ROW_H: f32 = 44.0;
/// Height of the toolbar.
const BAR_H: f32 = 36.0;

/// Vault › Drive Sync.
pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let view = view(&app.drives, &app.prefs);
    app.drives.ui.selected = view.sel.map(|at| view.rows[at].id.clone());
    let mut acts = Vec::new();
    toolbar(ui, &view, &mut acts);
    ui.add_space(theme::SM);
    if view.rows.is_empty() {
        empty(ui);
    } else {
        body(ui, &view, &mut app.drives.ui.rename, &mut acts);
    }
    show_toast(&ctx, app.drives.ui.toast.as_ref());
    acts.extend(dialogs(app, &ctx));
    ui_jobs::apply(app, &ctx, acts);
}

fn empty(ui: &mut egui::Ui) {
    ui.add_space(theme::XL);
    ui.vertical_centered(|ui| {
        icons::show(ui, Glyph::Vault(VaultGlyph::Drive), 40.0, theme::muted(ui));
        ui.add_space(theme::SM);
        ui.label(RichText::new("No drives yet").size(16.0).strong());
        ui.add_space(theme::XS);
        ui.set_max_width(440.0);
        widgets::caption(
            ui,
            "Connect a USB drive, then choose Add drive. SweepLoom copies the folders you pick onto it, and can start by itself when the drive is connected.",
        );
    });
}

fn toolbar(ui: &mut egui::Ui, view: &View, acts: &mut Vec<Act>) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, BAR_H),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(BAR_H);
            let menu = ui.menu_button("+ Add drive", |ui| add_menu(ui, view, acts));
            if menu.response.clicked() {
                acts.push(Act::OpenAdd);
            }
            let any = view.rows.iter().any(|row| row.present);
            if widgets::button(ui, "Sync all now", any && !view.busy).clicked() {
                acts.push(Act::SyncAll);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                right_note(ui, view, acts)
            });
        },
    );
}

fn right_note(ui: &mut egui::Ui, view: &View, acts: &mut Vec<Act>) {
    if view.damaged {
        if widgets::link_chip(ui, "Show file").clicked() {
            acts.push(Act::ShowFile);
        }
        ui.add(
            egui::Label::new(
                RichText::new("Drive settings were damaged and reset.")
                    .size(12.5)
                    .color(theme::tone(ui, Tone::Caution)),
            )
            .truncate(),
        );
        return;
    }
    let text = match view.running.as_ref() {
        Some(run) => format!("Syncing {}%", run.pct()),
        None if view.busy => "Working\u{2026}".to_owned(),
        None => "Idle \u{b7} next: on connect".to_owned(),
    };
    ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
}

/// What the Add menu says when it has nothing to offer. A connected drive that is already in
/// the list on the left is not offered again, and the page must say so instead of claiming that
/// no drive is connected. Other connected drives may be unusable (no letter, unformatted), so
/// the text does not claim that every connected drive is added.
pub(super) fn empty_menu_text(added_drive_present: bool) -> &'static str {
    if added_drive_present {
        "No other drive can be added. Connected drives are already added or cannot be used."
    } else {
        "No other drive is connected."
    }
}

fn add_menu(ui: &mut egui::Ui, view: &View, acts: &mut Vec<Act>) {
    ui.set_min_width(300.0);
    if let Some(text) = &view.loading {
        widgets::caption(ui, text);
        return;
    }
    let Some(list) = &view.volumes else {
        widgets::caption(ui, "Reading drives\u{2026}");
        return;
    };
    if list.is_empty() {
        widgets::caption(ui, empty_menu_text(view.rows.iter().any(|row| row.present)));
    }
    for volume in list {
        if ui.button(volume.menu_text()).clicked() {
            acts.push(Act::PickVolume(volume.clone()));
            ui.close();
        }
    }
}

fn body(ui: &mut egui::Ui, view: &View, rename: &mut Option<String>, acts: &mut Vec<Act>) {
    let height = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        ui.allocate_ui_with_layout(vec2(LIST_W, height), Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(height);
            ui.set_max_height(height);
            drive_list(ui, view, acts);
        });
        let width = ui.available_width();
        ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(height);
            ui.set_max_height(height);
            ui_drive::detail(ui, view, rename, acts);
        });
    });
}

fn drive_list(ui: &mut egui::Ui, view: &View, acts: &mut Vec<Act>) {
    super::scroll::boxed(ui, "sync-drives", None, [false, false], |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (at, row) in view.rows.iter().enumerate() {
            if list_row(ui, row, view.sel == Some(at)).clicked() {
                acts.push(Act::Select(row.id.clone()));
            }
        }
    });
}

/// The second line of a drive in the list: a tone and a sentence.
pub(super) fn sub_text(row: &DriveRow, armed_label: bool) -> (Tone, String) {
    let (tone, text) = match &row.state {
        RowState::Absent => (Tone::Muted, "Not connected".to_owned()),
        RowState::Settling => (Tone::Muted, "Checking\u{2026}".to_owned()),
        RowState::Locked => (Tone::Caution, "Locked".to_owned()),
        RowState::Idle { .. } => (Tone::Ok, "Connected".to_owned()),
        RowState::Queued => (Tone::Caution, "Connected \u{b7} queued".to_owned()),
        RowState::Running { pct } => (Tone::Info, format!("Connected \u{b7} syncing {pct}%")),
        RowState::NeedsReview => (Tone::Caution, "Connected \u{b7} needs review".to_owned()),
        RowState::Failed => (Tone::Warn, "Connected \u{b7} last run failed".to_owned()),
    };
    let armed = armed_label || row.armed;
    (
        tone,
        if armed {
            format!("{text} \u{b7} armed")
        } else {
            text
        },
    )
}

fn list_row(ui: &mut egui::Ui, row: &DriveRow, selected: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let inset = theme::inset(ui);
    if selected {
        ui.painter().rect_filled(rect, 8.0, inset);
    } else if response.hovered() {
        ui.painter().rect_filled(
            rect,
            8.0,
            theme::lerp(egui::Color32::TRANSPARENT, inset, 0.6),
        );
    }
    let ink = ui.visuals().text_color();
    let glyph =
        egui::Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(20.0, 20.0));
    icons::paint(
        ui.painter(),
        Glyph::Vault(VaultGlyph::Drive),
        glyph,
        theme::muted(ui),
    );
    let text = rect.shrink2(vec2(40.0, 0.0));
    let letter = row.letter.map(|c| format!("{c}:")).unwrap_or_default();
    ui.painter().text(
        egui::pos2(rect.right() - 10.0, text.top() + 14.0),
        Align2::RIGHT_CENTER,
        letter,
        egui::FontId::proportional(12.5),
        theme::muted(ui),
    );
    let name = egui::pos2(text.left(), text.top() + 14.0);
    let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
        egui::pos2(name.x, rect.top()),
        egui::pos2(rect.right() - 40.0, rect.bottom()),
    ));
    clip.text(
        name,
        Align2::LEFT_CENTER,
        &row.name,
        egui::FontId::proportional(13.5),
        ink,
    );
    let (tone, sub) = sub_text(row, false);
    let dot = egui::pos2(text.left() + 4.0, text.top() + 31.0);
    ui.painter().circle_filled(dot, 3.5, theme::tone(ui, tone));
    let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
        egui::pos2(dot.x, rect.top()),
        egui::pos2(rect.right() - 6.0, rect.bottom()),
    ));
    clip.text(
        dot + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        sub,
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
    widgets::pointer(response)
}

fn show_toast(ctx: &egui::Context, toast: Option<&Toast>) {
    let Some(toast) = toast.filter(|toast| toast.alive(Instant::now())) else {
        return;
    };
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
    egui::Area::new(egui::Id::new("drive-sync-toast"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let color = theme::tone(ui, toast.tone);
                ui.label(RichText::new(&toast.text).color(color));
            });
        });
}
