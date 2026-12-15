//! The right pane of Vault › Drive Sync: one drive, its status slot, toggles, folders and buttons
//! (B.7). Heights follow the spec: 22, 18, 32 (slot), 3 x 24, 28, jobs (trailing), 24, 22, 32.

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};
use sweeploom_drivesync::DriveConfig;

use super::ui_parts::{folders_header, last_text, now_ms, toggles};
use super::ui_tab::{Act, View};
use super::{Ask, DriveId, DriveRow, RowState, ui_jobs};
use crate::format::format_bytes;
use crate::theme;
use crate::widgets;

pub(super) use super::ui_parts::{
    LOCK_NOTICE, info_text, num, open_in_manager, review_text, toggle,
};
pub(super) use super::ui_slot::slot;

use super::ui_slot::slot_row;

/// Draw the pane of the selected drive.
pub(super) fn detail(
    ui: &mut egui::Ui,
    view: &View,
    rename: &mut Option<String>,
    acts: &mut Vec<Act>,
) {
    let Some(row) = view.sel.map(|at| &view.rows[at]) else {
        return;
    };
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.spacing_mut().interact_size.y = 24.0;
    title_row(ui, row, rename, acts);
    info_row(ui, view, row);
    let slot = slot(view, row);
    if let Some(slot) = &slot {
        slot_row(ui, slot, row, acts);
    }
    let Some(drive) = &view.drive else {
        return;
    };
    toggles(ui, view, drive, row, acts);
    folders_header(ui, drive, acts);
    let running = view.running.is_some() || matches!(row.state, RowState::Running { .. });
    let last_row = slot.is_none();
    let below = 32.0 + if last_row { 24.0 } else { 0.0 } + if running { 22.0 } else { 0.0 };
    let gaps = 4.0 * (1.0 + f32::from(last_row) + f32::from(running));
    widgets::fit::trailing(ui, below + gaps, |ui, _| {
        ui_jobs::list(ui, view, drive, row, acts)
    });
    if last_row {
        last_run_row(ui, view, row, acts);
    }
    if running {
        progress_row(ui, view, row);
    }
    buttons(ui, view, drive, row, acts);
}

fn title_row(ui: &mut egui::Ui, row: &DriveRow, rename: &mut Option<String>, acts: &mut Vec<Act>) {
    widgets::row(ui, 22.0, |ui| {
        if let Some(text) = rename {
            let edit = ui.add(egui::TextEdit::singleline(text).desired_width(200.0));
            edit.request_focus();
            let (enter, esc) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if enter && !text.trim().is_empty() {
                acts.push(Act::Rename(row.id.clone(), text.trim().to_owned()));
            }
            if enter || esc {
                *rename = None;
            }
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            title_menu(ui, &row.id, acts);
            if widgets::button(ui, "Rename", true).clicked() {
                *rename = Some(row.name.clone());
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(&row.name).size(16.0).strong()).truncate());
            });
        });
    });
}

fn title_menu(ui: &mut egui::Ui, id: &DriveId, acts: &mut Vec<Act>) {
    ui.menu_button(RichText::new("\u{2026}").size(15.0), |ui| {
        let mut pick = |ui: &mut egui::Ui, text: &str, act: Act| {
            if ui.button(text).clicked() {
                acts.push(act);
                ui.close();
            }
        };
        pick(ui, "Open on drive", Act::OpenOnDrive(id.clone()));
        pick(ui, "Settings\u{2026}", Act::Settings);
        pick(ui, "Clean archive\u{2026}", Act::AskClean(id.clone()));
        pick(ui, "Forget drive", Act::AskForget(id.clone()));
    });
}

fn info_row(ui: &mut egui::Ui, view: &View, row: &DriveRow) {
    let text = RichText::new(info_text(view, row))
        .size(12.5)
        .color(theme::muted(ui));
    widgets::row(ui, 18.0, |ui| {
        ui.add(egui::Label::new(text).truncate());
    });
}

fn last_run_row(ui: &mut egui::Ui, view: &View, row: &DriveRow, acts: &mut Vec<Act>) {
    let text = last_text(&view.last, now_ms()).unwrap_or_else(|| "No run yet.".to_owned());
    widgets::row(ui, 24.0, |ui| {
        ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
        if !view.last.is_empty() && widgets::link_chip(ui, "Report").clicked() {
            acts.push(Act::Report(row.id.clone(), None));
        }
    });
}

fn progress_row(ui: &mut egui::Ui, view: &View, row: &DriveRow) {
    let pct = match (&view.running, &row.state) {
        (Some(run), _) => run.pct(),
        (None, RowState::Running { pct }) => *pct,
        _ => 0,
    };
    let detail = view.running.as_ref().map_or_else(String::new, |run| {
        let p = &run.progress;
        let file = p
            .current
            .as_ref()
            .map(|rel| rel.0.replace('/', "\\"))
            .unwrap_or_default();
        format!(
            "{pct}% \u{b7} {} of {} \u{b7} {file}",
            format_bytes(p.bytes_done),
            format_bytes(p.bytes_total)
        )
    });
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let bar = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 60.0, rect.center().y),
        vec2(120.0, 8.0),
    );
    ui.painter().rect_filled(bar, 4.0, theme::inset(ui));
    let fill = egui::Rect::from_min_size(bar.min, vec2(bar.width() * f32::from(pct) / 100.0, 8.0));
    ui.painter().rect_filled(fill, 4.0, theme::accent());
    let text = if detail.is_empty() {
        format!("{pct}%")
    } else {
        detail
    };
    let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
        egui::pos2(bar.right() + 8.0, rect.top()),
        rect.max,
    ));
    clip.text(
        egui::pos2(bar.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
}

fn buttons(
    ui: &mut egui::Ui,
    view: &View,
    drive: &DriveConfig,
    row: &DriveRow,
    acts: &mut Vec<Act>,
) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, 32.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            let running = matches!(row.state, RowState::Running { .. }) || view.running.is_some();
            let ready = row.present
                && !running
                && row.state != RowState::Locked
                && row.state != RowState::Settling;
            let has_jobs = drive.jobs.iter().any(|job| job.enabled);
            if ready && !row.sure {
                let copy = row.ask == Some(Ask::SerialChanged);
                let yes = if copy { "Use it" } else { "Use this drive" };
                if widgets::button(ui, yes, true).clicked() {
                    acts.push(Act::Confirm(row.id.clone()));
                }
                if copy && widgets::button(ui, "Not this drive", true).clicked() {
                    acts.push(Act::Decline(row.id.clone()));
                }
            }
            let ready = ready && row.sure;
            if widgets::button(ui, "Sync now", ready && has_jobs).clicked() {
                acts.push(Act::Sync(row.id.clone()));
            }
            if widgets::button(ui, "Preview", ready && has_jobs).clicked() {
                acts.push(Act::PreviewJob(row.id.clone(), String::new()));
            }
            let stoppable = running || row.state == RowState::Queued;
            if widgets::button(ui, "Stop", stoppable).clicked() {
                acts.push(Act::Stop(row.id.clone()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(&view.rate).size(12.5).color(theme::muted(ui)));
            });
        },
    );
}
