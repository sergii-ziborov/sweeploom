//! The first-run, locked and missing cards (A.8). Unavailable unlock methods are not drawn.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, TextEdit, vec2};

use super::jobs::Job;
use super::parts::{self, centered_card, hero, muted, tone_line};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph, VaultGlyph};
use crate::theme::{self, Tone};
use crate::widgets;

/// The folder row: the path and Choose… (hidden where there is no dialog).
fn folder_row(app: &mut SweepLoomApp, ui: &mut egui::Ui, for_new: bool) {
    let can_pick = crate::edition::STORE || cfg!(any(windows, target_os = "macos"));
    ui.horizontal(|ui| {
        ui.label(RichText::new("Folder").color(theme::muted(ui)));
        let choose = if can_pick { 84.0 } else { 0.0 };
        let width = (ui.available_width() - choose - 8.0).max(80.0);
        let text = if for_new {
            &mut app.vault.card.new_folder
        } else {
            &mut app.vault.folder
        };
        ui.add(TextEdit::singleline(text).desired_width(width));
        if can_pick && widgets::button(ui, "Choose\u{2026}", !app.vault.busy()).clicked() {
            let grant = crate::edition::STORE
                .then(|| app.grant_folder(None).into_iter().next())
                .flatten();
            app.vault.pick_folder(grant, for_new);
        }
    });
}

/// A passphrase box with an eye. Returns the response of the text box.
fn pass_row(
    ui: &mut egui::Ui,
    text: &mut String,
    show: &mut bool,
    enabled: bool,
    id: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        // The box's own margin (4 a side, outside `desired_width`), the gap and the 24 px eye.
        let eye = 24.0 + ui.spacing().item_spacing.x + 8.0 + 2.0;
        let width = (ui.available_width() - eye).max(80.0);
        let response = ui.add_enabled(
            enabled,
            TextEdit::singleline(text)
                .password(!*show)
                .id(egui::Id::new(id))
                .desired_width(width),
        );
        let glyph = Glyph::Vault(if *show {
            VaultGlyph::EyeOff
        } else {
            VaultGlyph::Eye
        });
        if parts::icon_button(ui, glyph, if *show { "Hide" } else { "Show" }, true).clicked() {
            *show = !*show;
        }
        response
    })
    .inner
}

/// The first local read is still pending, or failed without disproving the saved state.
pub(super) fn loading(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    centered_card(ui, vec2(400.0, 190.0), |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        hero(ui, parts::key(), 36.0);
        ui.label(RichText::new("Checking your vault").size(18.0).strong());
        if let Some(error) = app.vault.error.clone() {
            tone_line(ui, &error, Tone::Warn);
            widgets::caption(ui, "Your saved folder and open session have been kept.");
            if widgets::button(ui, "Retry", !app.vault.busy()).clicked() {
                app.vault.error = None;
                app.vault.reload();
            }
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                muted(ui, "Reading the saved folder and session…");
            });
        }
    });
}

/// First run, and "Create new vault" from the lock card.
pub(super) fn first_run(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if app.vault.card.new_folder.is_empty() {
        let base = app.locations.home.join("Documents").join("SweepLoom Vault");
        app.vault.card.new_folder = base.display().to_string();
    }
    centered_card(ui, vec2(440.0, 400.0), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        hero(ui, parts::key(), 40.0);
        ui.label(RichText::new("Create your vault").size(18.0).strong());
        let device = crate::os_words::this_device();
        widgets::caption(
            ui,
            format!("Passwords, tokens, passkeys and notes, encrypted on {device}."),
        );
        folder_row(app, ui, true);
        let busy = app.vault.busy();
        let card = &mut app.vault.card;
        pass_row(
            ui,
            &mut card.pass,
            &mut card.show,
            !busy,
            "vault.first.pass",
        );
        let repeat = ui.add_enabled(
            !busy,
            TextEdit::singleline(&mut *card.repeat)
                .password(!card.show)
                .hint_text("Repeat the passphrase")
                .desired_width(f32::INFINITY),
        );
        strength_line(ui, &card.pass);
        let mismatch = !card.repeat.is_empty() && *card.pass != *card.repeat;
        if mismatch {
            tone_line(ui, "The two passphrases differ.", Tone::Warn);
        }
        if cfg!(windows) && app.vault.hello.supported == Some(true) {
            let label = "Unlock with Windows Hello after creating";
            widgets::check_label(ui, &mut app.vault.card.hello_create, label);
        }
        let ready = !app.vault.card.pass.is_empty()
            && !mismatch
            && !app.vault.card.repeat.is_empty()
            && !busy;
        let enter = repeat.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        ui.add_space(4.0);
        ui.add_enabled_ui(ready, |ui| {
            if widgets::primary_button(ui, "Create vault").clicked() || (enter && ready) {
                app.vault.submit_create(ui.ctx());
            }
        });
        if !app.vault.folder.trim().is_empty() && widgets::button(ui, "Back", !busy).clicked() {
            app.vault.card.create_new = false;
        }
        if open_link(ui, "Open an existing vault folder\u{2026}") {
            let grant = crate::edition::STORE
                .then(|| app.grant_folder(None).into_iter().next())
                .flatten();
            app.vault.card.create_new = false;
            app.vault.pick_folder(grant, false);
        }
        tone_line(
            ui,
            "There is no recovery. Write the passphrase down somewhere safe.",
            Tone::Caution,
        );
    });
}

fn open_link(ui: &mut egui::Ui, text: &str) -> bool {
    let link = RichText::new(text).size(12.5).color(theme::accent());
    widgets::pointer(ui.add(egui::Label::new(link).sense(egui::Sense::click()))).clicked()
}

/// The strength meter and its label.
fn strength_line(ui: &mut egui::Ui, pass: &str) {
    let score = sweeploom_vault::strength(pass);
    let tone = match score.score {
        0 | 1 => Tone::Warn,
        2 => Tone::Caution,
        _ => Tone::Ok,
    };
    ui.horizontal(|ui| {
        let fill = if pass.is_empty() {
            0.0
        } else {
            f32::from(score.score + 1) / 5.0
        };
        widgets::meter(ui, fill, theme::tone(ui, tone), 150.0, 6.0);
        let text = if pass.is_empty() {
            String::new()
        } else {
            format!("{} \u{00b7} {:.0} bits", score.label, score.bits)
        };
        muted(ui, &text);
    });
}

/// The lock card.
pub(super) fn locked(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if app.vault.card.create_new {
        first_run(app, ui);
        return;
    }
    let now = Instant::now();
    let working = app.vault.status() == super::state::VaultStatus::Unlocking;
    let wait = app.vault.card.wait_s(now);
    centered_card(ui, vec2(420.0, 330.0), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        hero(ui, Glyph::Tab(TabGlyph::Lock), 40.0);
        ui.label(RichText::new("Vault is locked").size(18.0).strong());
        let folder = app.vault.folder.clone();
        ui.add(
            egui::Label::new(RichText::new(folder).size(12.0).color(theme::muted(ui))).truncate(),
        );
        if let Some(note) = app.vault.lock_note.clone() {
            tone_line(ui, &note, Tone::Muted);
        }
        passphrase_block(app, ui, working, wait);
        methods(app, ui, working);
        ui.horizontal(|ui| {
            if open_link(ui, "Use another vault folder\u{2026}") {
                let grant = crate::edition::STORE
                    .then(|| app.grant_folder(None).into_iter().next())
                    .flatten();
                app.vault.pick_folder(grant, false);
            }
            if open_link(ui, "Create new\u{2026}") {
                app.vault.card.create_new = true;
            }
        });
    });
}

fn passphrase_block(app: &mut SweepLoomApp, ui: &mut egui::Ui, working: bool, wait: u64) {
    let shake = std::mem::take(&mut app.vault.card.shake);
    if shake > 0 {
        ui.add_space(if shake % 2 == 1 { 6.0 } else { 0.0 });
        ui.ctx().request_repaint();
        app.vault.card.shake = shake - 1;
    }
    let card = &mut app.vault.card;
    let response = pass_row(
        ui,
        &mut card.pass,
        &mut card.show,
        !working,
        "vault.lock.pass",
    );
    if sweeploom_oskit::keys::caps_lock() == Some(true) && response.has_focus() {
        tone_line(ui, "Caps Lock is on", Tone::Caution);
    }
    if app.vault.card.refused {
        tone_line(ui, "Passphrase refused", Tone::Warn);
    } else if let Some(error) = app.vault.card.error.clone() {
        tone_line(ui, &error, Tone::Muted);
    }
    if wait > 0 {
        muted(ui, &format!("Try again in {wait} s"));
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let ready = !app.vault.card.pass.is_empty() && !working && wait == 0;
    if working {
        ui.horizontal(|ui| {
            ui.spinner();
            muted(ui, "Unlocking\u{2026}");
        });
    }
    ui.add_enabled_ui(ready, |ui| {
        if widgets::primary_button(ui, "Unlock").clicked() || (enter && ready) {
            app.vault.submit_unlock(ui.ctx());
        }
    });
}

/// Unlock methods besides the passphrase. A method this PC cannot use is not drawn.
fn methods(app: &mut SweepLoomApp, ui: &mut egui::Ui, working: bool) {
    let folder = PathBuf::from(app.vault.folder.trim());
    let idle = app.vault.cfg.idle;
    if cfg!(windows)
        && app.vault.hello.supported == Some(true)
        && app.vault.hello.slot
        && widgets::button(ui, "Unlock with Windows Hello", !working).clicked()
    {
        app.vault.run(ui.ctx(), Job::Hello { folder, idle });
    } else if crate::os_words::biometric().is_some()
        && !cfg!(windows)
        && widgets::button(ui, "Unlock with Touch ID or passkey", !working).clicked()
    {
        app.vault.run(ui.ctx(), Job::Prf { folder, idle });
    }
}

/// The saved folder's drive is absent.
pub(super) fn missing(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    centered_card(ui, vec2(420.0, 200.0), |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        hero(ui, Glyph::Vault(VaultGlyph::Drive), 32.0);
        ui.label(
            RichText::new("Vault folder not available")
                .size(16.0)
                .strong(),
        );
        let text = format!(
            "The vault folder {} is not available. Connect the drive that holds it, or choose another folder.",
            parts::plain(&app.vault.folder, 80)
        );
        widgets::caption(ui, text);
        if widgets::button(ui, "Choose folder\u{2026}", true).clicked() {
            let grant = crate::edition::STORE
                .then(|| app.grant_folder(None).into_iter().next())
                .flatten();
            app.vault.pick_folder(grant, false);
        }
    });
}
