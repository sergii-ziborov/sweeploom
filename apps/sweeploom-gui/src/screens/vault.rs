//! The Vault screen: 1Password-style items, Drive Sync and Pins as header tabs (A.8).
//!
//! `screens/mod.rs` is frozen, so this file mounts the Vault modules with `#[path]`, the way the
//! old `vault_work.rs` did. Names only on screen, secrets on demand, a lock that every reader
//! enforces. The work runs on `sweeploom-vault` threads (`vault_jobs`).

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::top_tabs::VaultView;

#[path = "vault_access.rs"]
mod access;
#[path = "vault_api.rs"]
mod api;
#[path = "vault_apply.rs"]
mod apply;
#[path = "vault_approvals.rs"]
mod approvals;
#[path = "vault_cards.rs"]
mod cards;
#[path = "vault_detail.rs"]
mod detail;
#[path = "vault_dialogs.rs"]
mod dialogs;
#[path = "vault_edit.rs"]
mod edit;
#[path = "vault_edit_fields.rs"]
mod edit_fields;
#[path = "vault_edit_pane.rs"]
mod edit_pane;
#[path = "vault_edit_quick.rs"]
mod edit_quick;
#[path = "vault_empty.rs"]
mod empty;
#[path = "vault_field_extras.rs"]
mod field_extras;
#[path = "vault_fields.rs"]
mod fields;
#[path = "vault_gen.rs"]
mod generator;
#[path = "vault_header.rs"]
mod header;
#[path = "vault_import.rs"]
mod import;
#[path = "vault_items.rs"]
mod items;
#[path = "vault_jobs.rs"]
mod jobs;
#[path = "vault_lock.rs"]
mod lock;
#[path = "vault_parts.rs"]
mod parts;
#[path = "vault_pins.rs"]
mod pins;
#[path = "vault_recover.rs"]
mod recover;
#[path = "vault_restore.rs"]
mod restore;
#[path = "vault_reveal.rs"]
mod reveal;
#[path = "vault_rotate.rs"]
mod rotate;
#[path = "vault_scroll.rs"]
mod scroll;
#[path = "vault_state.rs"]
pub(in crate::screens) mod state;
#[path = "vault_status.rs"]
mod status;
#[path = "vault_tick.rs"]
mod tick;
#[path = "vault_toast.rs"]
mod toast;
#[path = "vault_toolbar.rs"]
mod toolbar;
#[path = "vault_usage.rs"]
mod usage;
#[path = "vault_view.rs"]
mod view;

#[cfg(any(test, debug_assertions))]
#[path = "vault_fake.rs"]
mod fake;
#[cfg(test)]
#[path = "vault_render_tests.rs"]
mod render_tests;
#[cfg(test)]
#[path = "vault_support.rs"]
pub(crate) mod support;
#[cfg(test)]
#[path = "vault_ui_tests.rs"]
mod ui_tests;

use super::vault_clip as clip;
use super::vault_logins as logins;
pub(in crate::screens) use dialogs::draw as draw_dialogs;
use state::VaultStatus;

/// Items, Drive Sync and Pins.
pub fn ui_vault(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    match app.vault_view {
        VaultView::Sync if !crate::edition::STORE => crate::drives::ui(app, ui),
        VaultView::Pins => pins::ui(app, ui),
        _ => items_tab(app, ui),
    }
}

fn items_tab(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    app.vault.drawn_frame = ctx.cumulative_frame_nr();
    app.vault.hwnd = app.main_hwnd;
    let content = ui.max_rect();
    match app.vault.status() {
        VaultStatus::Loading => cards::loading(app, ui),
        VaultStatus::NoVault => cards::first_run(app, ui),
        VaultStatus::FileMissing => recover::file_missing(app, ui),
        VaultStatus::Locked | VaultStatus::Unlocking => cards::locked(app, ui),
        VaultStatus::Missing => cards::missing(app, ui),
        VaultStatus::Unreadable(kind) => recover::unreadable(app, ui, kind),
        VaultStatus::Unlocked { .. } => items::unlocked(app, ui),
    }
    overlays(app, &ctx, content);
}

/// Everything that floats: toast, generator, import, Large type and the dialogs.
fn overlays(app: &mut SweepLoomApp, ctx: &egui::Context, content: egui::Rect) {
    if let toast::Act::Undo(name) = app.vault.toasts.draw(ctx, content) {
        app.vault.run(ctx, jobs::Job::Restore { name });
    }
    generator_overlay(app, ctx, content);
    if app.vault.unlocked {
        import::draw(app, ctx);
        field_extras::large_type(app, ctx);
    }
    dialogs::draw(app, ctx);
    let secrets = app.vault.secrets_on_screen();
    let allowed = app.vault.cfg.capture;
    let hwnd = app.main_hwnd;
    app.vault.reveal.sync_capture(hwnd, allowed, secrets);
}

fn generator_overlay(app: &mut SweepLoomApp, ctx: &egui::Context, content: egui::Rect) {
    use generator::{Act, Target};
    let act = generator::draw(ctx, &mut app.vault.generator, content, "Copy");
    match act {
        Act::None => return,
        Act::Cancel => {}
        Act::Use(Target::Field(id), value) => {
            if let Some(form) = app.vault.edit.as_mut()
                && let Some(field) = form.fields.iter_mut().find(|field| field.id == id)
            {
                field.value = value;
                field.loaded = true;
                field.changed = true;
                field.eye = true;
                form.touched = true;
            }
        }
        Act::Use(Target::Copy, value) => {
            let secs = app.vault.cfg.clip_s;
            app.vault.copy_text("password", &value, secs);
        }
    }
    app.vault.generator.write_prefs(&mut app.prefs.vault);
    app.persist_prefs();
    app.vault.generator.close();
}
