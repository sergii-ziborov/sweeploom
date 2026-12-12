//! Small pieces of the drive pane: its sentences, the toggle rows and the folders header.

use std::path::Path;

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};
use sweeploom_drivesync::{DriveConfig, ReviewReason};

use super::config_io::LastRun;
use super::ui_tab::{Act, View};
use super::{DriveId, DriveRow};
use crate::format::format_bytes;
use crate::os_words;
use crate::theme;
use crate::widgets;

/// The notice under the lock-on-removal toggle (C.4).
pub(super) const LOCK_NOTICE: &str = "This is a convenience lock, not a security boundary. It works only while SweepLoom is running and after SweepLoom has seen the drive. Anyone who knows your Windows password, PIN or Windows Hello can still sign in. Use it to lock quickly when you walk away with the drive.";

/// One sentence for a plan that needs a person.
pub(super) fn review_text(reason: &ReviewReason) -> String {
    match reason {
        ReviewReason::FirstMirror => "Review needed: this is the first Mirror run.".to_owned(),
        ReviewReason::ManyDeletes { files, pct } => {
            format!(
                "Review needed: {} files would be deleted ({pct}%).",
                num(*files)
            )
        }
        ReviewReason::ManyChanges { files, pct } => {
            format!(
                "Review needed: {} files would change ({pct}%).",
                num(*files)
            )
        }
        ReviewReason::EmptySource => "Review needed: the source folder is empty.".to_owned(),
        ReviewReason::ManifestMissing => {
            "Review needed: the sync record on the drive is missing.".to_owned()
        }
    }
}

/// `1204` as "1,204".
pub(super) fn num(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "BACKUP-64 \u{b7} exFAT \u{b7} 64 GB \u{b7} 31.2 GB free \u{b7} E:".
pub(super) fn info_text(view: &View, row: &DriveRow) -> String {
    let mut parts = Vec::new();
    if let Some(drive) = &view.drive {
        parts.extend([
            drive.key.label.clone(),
            drive.key.fs.clone(),
            format_bytes(drive.key.size),
        ]);
        parts.extend(view.free.map(|free| format!("{} free", format_bytes(free))));
    }
    parts.extend(row.letter.map(|c| format!("{c}:")));
    parts.retain(|part| !part.is_empty());
    parts.join(" \u{b7} ")
}

/// A 24-pt row with a checkbox and a label. Returns the new value when it changed.
pub(super) fn toggle(
    ui: &mut egui::Ui,
    on: bool,
    text: &str,
    enabled: bool,
    indent: f32,
) -> Option<bool> {
    let width = ui.available_width();
    let mut value = on;
    ui.allocate_ui_with_layout(
        vec2(width, 24.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(indent);
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut changed = widgets::check_enabled(ui, &mut value, enabled).changed();
            let ink = if enabled {
                ui.visuals().text_color()
            } else {
                theme::muted(ui)
            };
            let label = ui.add(egui::Label::new(RichText::new(text).color(ink)).sense(
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            ));
            if enabled && label.clicked() {
                value = !value;
                changed = true;
            }
            changed.then_some(value)
        },
    )
    .inner
}

pub(super) fn toggles(
    ui: &mut egui::Ui,
    view: &View,
    drive: &DriveConfig,
    row: &DriveRow,
    acts: &mut Vec<Act>,
) {
    let id = row.id.clone();
    if let Some(on) = toggle(
        ui,
        drive.auto_start,
        "Sync automatically when connected",
        true,
        0.0,
    ) {
        acts.push(Act::SetAuto(id.clone(), on));
    }
    if !cfg!(windows) {
        return;
    }
    let master = view.master;
    let lock_text = format!(
        "Lock {} when this drive is removed",
        os_words::this_device()
    );
    ui.horizontal(|ui| {
        if let Some(on) = toggle(ui, drive.lock_on_removal && master, &lock_text, master, 0.0) {
            acts.push(Act::SetLock(id.clone(), on));
        }
        let hint = if master {
            LOCK_NOTICE
        } else {
            "Turned off in Settings \u{203a} Drive Sync."
        };
        widgets::info_mark(ui, hint);
    });
    let enabled = master && drive.lock_on_removal;
    if let Some(on) = toggle(
        ui,
        drive.lock_vault_on_removal,
        "Also lock the vault",
        enabled,
        24.0,
    ) {
        acts.push(Act::SetLockVault(id, on));
    }
}

pub(super) fn folders_header(ui: &mut egui::Ui, drive: &DriveConfig, acts: &mut Vec<Act>) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, 28.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(
                RichText::new("FOLDERS")
                    .size(12.0)
                    .strong()
                    .color(theme::muted(ui)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let id = DriveId(drive.id.clone());
                let ok =
                    !drive.key.serial_only && drive.jobs.len() < sweeploom_drivesync::LIMITS.jobs;
                if widgets::button(ui, "+ Add folder", ok).clicked() {
                    acts.push(Act::AddFolder(id));
                }
            });
        },
    );
}

/// "Last run 3 h ago \u{b7} 1,204 files \u{b7} 2.3 GB \u{b7} 0 errors".
pub(super) fn last_text(runs: &[LastRun], now_ms: u64) -> Option<String> {
    let finished = runs.iter().map(|run| run.finished_ms).max()?;
    let files: usize = runs.iter().map(|run| run.files).sum();
    let bytes: u64 = runs.iter().map(|run| run.bytes).sum();
    let errors: usize = runs.iter().map(|run| run.errors.len()).sum();
    let tail = if errors == 1 {
        "1 error".to_owned()
    } else {
        format!("{errors} errors")
    };
    Some(format!(
        "Last run {} \u{b7} {} files \u{b7} {} \u{b7} {tail}",
        crate::format::ago(now_ms, finished),
        num(files),
        format_bytes(bytes)
    ))
}

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Open a folder in the file manager.
pub(super) fn open_in_manager(path: &Path) {
    #[cfg(windows)]
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    let _ = command.arg(path).spawn();
}
