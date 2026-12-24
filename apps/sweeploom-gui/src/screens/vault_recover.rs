//! `FileMissing` and `Unreadable` cards (A.8) and the restore flow. A reachable folder whose file is
//! gone never offers to create a new empty vault next to its backups, and a restore tests the chosen
//! file with the passphrase in memory before it replaces anything.

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, TextEdit, vec2};
use sweeploom_vault::Error;
use zeroize::Zeroizing;

use super::api::Candidate;
use super::jobs::Job;
use super::parts::{self, centered_card, hero, tone_line};
use super::state::{Dialog, UnreadableKind, VaultScreen};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::theme::Tone;
use crate::widgets;

/// The list, the choice and the passphrase box of the restore flow.
#[derive(Default)]
pub(crate) struct Recover {
    pub(super) candidates: Vec<Candidate>,
    pub(super) selected: Option<usize>,
    pub(super) asking: bool,
    pub(super) pass: Zeroizing<String>,
    pub(super) error: Option<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The list of candidate files, three rows tall.
fn list(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let now = now_ms();
    if app.vault.recover.candidates.is_empty() {
        widgets::caption(ui, "No backup files were found in this folder.");
        return;
    }
    let selected = app.vault.recover.selected;
    let mut clicked = None;
    super::scroll::list("vault.recover.list", 84.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (index, item) in app.vault.recover.candidates.iter().enumerate() {
                let text = format!(
                    "{}   {}   {}",
                    item.name,
                    super::restore::size_text(item.size),
                    parts::ago(now, item.modified_ms)
                );
                let row = ui.selectable_label(selected == Some(index), text);
                if row.clicked() {
                    clicked = Some(index);
                }
            }
        });
    if clicked.is_some() {
        app.vault.recover.selected = clicked;
        app.vault.recover.error = None;
    }
}

/// "Restore from selected…" and its passphrase row.
fn restore_row(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let chosen = app
        .vault
        .recover
        .selected
        .and_then(|index| app.vault.recover.candidates.get(index).cloned());
    if app.vault.recover.asking && chosen.is_some() {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 90.0).max(80.0);
            let response = ui.add(
                TextEdit::singleline(&mut *app.vault.recover.pass)
                    .password(true)
                    .hint_text("Passphrase of that file")
                    .desired_width(width),
            );
            let enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let ready = !app.vault.recover.pass.is_empty() && !app.vault.busy();
            if (widgets::button(ui, "Restore", ready).clicked() || (enter && ready))
                && let Some(file) = chosen.as_ref().map(|item| item.path.clone())
            {
                let folder = PathBuf::from(app.vault.folder.trim());
                let pass = Zeroizing::new(app.vault.recover.pass.to_string());
                app.vault.recover.pass.clear();
                app.vault
                    .run(ui.ctx(), Job::RestoreFrom { folder, file, pass });
            }
        });
    }
    if let Some(error) = app.vault.recover.error.clone() {
        tone_line(ui, &error, Tone::Warn);
    }
}

/// "Vault file not found".
pub(super) fn file_missing(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    centered_card(ui, vec2(420.0, 300.0), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        hero(ui, Glyph::Tab(TabGlyph::Alert), 32.0);
        ui.label(RichText::new("Vault file not found").size(16.0).strong());
        let folder = parts::plain(&app.vault.folder, 70);
        widgets::caption(
            ui,
            format!("{folder} has no vault.slv.json. These files may hold your vault:"),
        );
        list(app, ui);
        restore_row(app, ui);
        buttons(app, ui, true);
    });
}

/// "The vault file is damaged" or "saved by a newer SweepLoom".
pub(super) fn unreadable(app: &mut SweepLoomApp, ui: &mut egui::Ui, kind: UnreadableKind) {
    centered_card(ui, vec2(420.0, 300.0), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        hero(ui, Glyph::Tab(TabGlyph::Alert), 32.0);
        match kind {
            UnreadableKind::Damaged => {
                ui.label(
                    RichText::new("The vault file is damaged")
                        .size(16.0)
                        .strong(),
                );
                let path = format!(
                    "{}\\vault.slv.json",
                    app.vault.folder.trim_end_matches(['\\', '/'])
                );
                widgets::caption(
                    ui,
                    format!(
                        "{} could not be read. Backups in this folder:",
                        parts::plain(&path, 80)
                    ),
                );
                list(app, ui);
                restore_row(app, ui);
                buttons(app, ui, false);
            }
            UnreadableKind::Newer => {
                ui.label(
                    RichText::new("This vault needs a newer SweepLoom")
                        .size(16.0)
                        .strong(),
                );
                widgets::caption(ui, Error::Newer.to_string());
                if widgets::button(ui, "Open folder", true).clicked() {
                    open_folder(&app.vault.folder);
                }
            }
        }
    });
}

/// The row of buttons under the list.
fn buttons(app: &mut SweepLoomApp, ui: &mut egui::Ui, missing: bool) {
    ui.horizontal(|ui| {
        let can = app.vault.recover.selected.is_some() && !app.vault.busy();
        if widgets::button(ui, "Restore from selected\u{2026}", can).clicked() {
            app.vault.recover.asking = true;
        }
        if missing {
            if widgets::button(ui, "Use another\u{2026}", true).clicked() {
                let grant = crate::edition::STORE
                    .then(|| app.grant_folder(None).into_iter().next())
                    .flatten();
                app.vault.pick_folder(grant, false);
            }
            let dots = parts::dots_button(ui, "More");
            egui::Popup::menu(&dots).show(|ui| {
                if ui.button("Create a new vault here\u{2026}").clicked() {
                    app.vault.dialog = Some(Dialog::CreateAnyway);
                }
            });
        } else {
            if widgets::button(ui, "Check again", !app.vault.busy()).clicked() {
                let folder = PathBuf::from(app.vault.folder.trim());
                app.vault.chosen(folder, false);
            }
            if widgets::button(ui, "Use another\u{2026}", !app.vault.busy()).clicked() {
                let grant = crate::edition::STORE
                    .then(|| app.grant_folder(None).into_iter().next())
                    .flatten();
                app.vault.pick_folder(grant, false);
            }
            if widgets::button(ui, "Open folder", true).clicked() {
                open_folder(&app.vault.folder);
            }
        }
    });
}

fn open_folder(folder: &str) {
    parts::open_folder(Path::new(folder.trim()));
}

impl VaultScreen {
    /// The confirm text behind "Create a new vault here".
    pub(super) fn create_anyway_text() -> &'static str {
        "The folder has backups of a vault. A new vault will not contain their items."
    }

    /// Go to the create form for the folder the file is missing from.
    pub(super) fn create_here(&mut self) {
        self.card.new_folder = self.folder.trim().to_owned();
        self.card.create_new = true;
        self.probe = super::api::Probe::Present;
        self.dialog = None;
        self.folder = String::new();
    }
}
