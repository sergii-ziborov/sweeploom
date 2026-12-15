//! The status slot of a drive: which sentence shows under the info line, and how it is drawn.

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};

use super::config_rules;
use super::ui_parts::review_text;
use super::ui_tab::{Act, View};
use super::{Ask, DriveId, DriveRow, RowState};
use crate::os_words;
use crate::theme::{self, Tone};
use crate::widgets;

/// What the status slot can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlotAct {
    Explorer,
    Report,
    Preview,
    Edit,
    Unlock,
    Autostart,
}

/// The one status row under the info line.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Slot {
    pub text: String,
    pub tone: Tone,
    pub spinner: bool,
    pub action: Option<(&'static str, SlotAct)>,
}

fn slot_of(text: &str, tone: Tone, action: Option<(&'static str, SlotAct)>) -> Slot {
    Slot {
        text: text.to_owned(),
        tone,
        spinner: false,
        action,
    }
}

/// The slot to show, in the order Locked > Failed > NeedsReview > Invalid > unverified > Queued >
/// autostart (B.7).
pub(super) fn slot(view: &View, row: &DriveRow) -> Option<Slot> {
    let note = &view.note;
    if row.state == RowState::Settling {
        return Some(Slot {
            spinner: true,
            ..slot_of("Checking the drive\u{2026}", Tone::Muted, None)
        });
    }
    if row.state == RowState::Locked {
        let text = format!(
            "Unlock the drive in {} to sync it.",
            os_words::file_manager()
        );
        let label = if cfg!(windows) {
            "Open File Explorer"
        } else {
            "Open"
        };
        return Some(slot_of(
            &text,
            Tone::Caution,
            Some((label, SlotAct::Explorer)),
        ));
    }
    if row.present && row.ask == Some(Ask::SerialChanged) {
        let text = super::guard_config::copy_prompt(&row.name);
        return Some(slot_of(&text, Tone::Caution, None));
    }
    if row.state == RowState::Failed || note.failed.is_some() {
        let why = note.failed.as_deref().unwrap_or("it did not finish");
        return Some(
            slot_of(
                &format!("Last run failed: {}", why.trim_end_matches('.')),
                Tone::Warn,
                Some(("Report", SlotAct::Report)),
            )
            .with_dot(),
        );
    }
    if row.state == RowState::NeedsReview || note.review.is_some() {
        let text = note
            .review
            .as_ref()
            .map_or_else(|| "Review needed.".to_owned(), review_text);
        return Some(slot_of(
            &text,
            Tone::Caution,
            Some(("Preview\u{2026}", SlotAct::Preview)),
        ));
    }
    if view
        .drive
        .as_ref()
        .is_some_and(|drive| config_rules::problem(drive).is_some())
    {
        return Some(slot_of(
            "Fix the settings of this drive.",
            Tone::Warn,
            Some(("Edit\u{2026}", SlotAct::Edit)),
        ));
    }
    if note.unverified {
        let text = "Vault backed up, not verified (the vault was locked).";
        return Some(slot_of(
            text,
            Tone::Caution,
            Some(("Unlock vault", SlotAct::Unlock)),
        ));
    }
    if row.state == RowState::Queued {
        let text = if view.windows_locked {
            "Waiting for you to sign in to Windows."
        } else {
            "Waiting for another sync to finish."
        };
        return Some(slot_of(text, Tone::Muted, None));
    }
    let wants_auto = view.drive.as_ref().is_some_and(|drive| drive.auto_start);
    if view.autostart_off && wants_auto {
        let text = "SweepLoom starts with Windows off: syncing only runs while SweepLoom is open.";
        return Some(slot_of(
            text,
            Tone::Muted,
            Some(("Turn on", SlotAct::Autostart)),
        ));
    }
    None
}

impl Slot {
    /// A failed slot reads "Last run failed: reason." with a closing dot.
    fn with_dot(mut self) -> Self {
        self.text.push('.');
        self
    }
}

pub(super) fn slot_row(ui: &mut egui::Ui, slot: &Slot, row: &DriveRow, acts: &mut Vec<Act>) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 8.0, theme::tone_bg(ui, slot.tone));
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(10.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    if let Some((label, act)) = slot.action
        && widgets::button(&mut inner, label, true).clicked()
    {
        acts.push(slot_act(act, &row.id));
    }
    inner.with_layout(Layout::left_to_right(Align::Center), |ui| {
        if slot.spinner {
            ui.add(egui::Spinner::new().size(14.0));
        }
        let color = theme::tone(ui, slot.tone);
        let label = egui::Label::new(RichText::new(&slot.text).size(12.5).color(color));
        // The copy question is long and must be read in full.
        ui.add(if slot.text.len() > 70 {
            label.wrap()
        } else {
            label.truncate()
        });
    });
}

fn slot_act(act: SlotAct, id: &DriveId) -> Act {
    match act {
        SlotAct::Explorer => Act::OpenOnDrive(id.clone()),
        SlotAct::Report => Act::Report(id.clone(), None),
        SlotAct::Preview => Act::PreviewJob(id.clone(), String::new()),
        SlotAct::Edit => Act::EditJob(id.clone(), String::new()),
        SlotAct::Unlock => Act::UnlockVault,
        SlotAct::Autostart => Act::TurnOnAutostart,
    }
}
