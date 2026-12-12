//! Vault shots (I.3 of the Vault spec): every state of the Items tab and Settings > Vault, on the fake
//! vault. They need `SWEEPLOOM_SHOTS_FAKE=vault`: without it they are skipped, so no shot ever reads a
//! real session or vault file.

use eframe::egui;

use super::setup::pick;
use super::{ShotSpec, TourPicks, shot, sized};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::screens::VaultFake;
use crate::top_tabs::{SettingsView, TabKey, VaultView};

/// Put the Vault screen into `state` on the Items tab, or skip the shot when the tour has no fake vault.
fn items(app: &mut SweepLoomApp, picks: &mut TourPicks, state: VaultFake) {
    if !picks.fake.vault {
        picks.skip = true;
        return;
    }
    pick(app, TabKey::Vault(VaultView::Items));
    app.vault.inject_fake(state);
}

/// Settings > Vault on a fake vault, or skip the shot when the tour has none.
fn settings(app: &mut SweepLoomApp, picks: &mut TourPicks, state: VaultFake) {
    if !picks.fake.vault {
        picks.skip = true;
        return;
    }
    app.vault.inject_fake(state);
    pick(app, TabKey::Settings(SettingsView::Vault));
}

macro_rules! vault_setup {
    ($name:ident, $state:expr) => {
        fn $name(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
            items(app, picks, $state);
        }
    };
}
vault_setup!(first_run, VaultFake::NoVault);
vault_setup!(locked, VaultFake::Locked);
vault_setup!(unlocked, VaultFake::Unlocked);
vault_setup!(reveal, VaultFake::Reveal);
vault_setup!(edit, VaultFake::Edit);
vault_setup!(attention, VaultFake::Attention);
vault_setup!(trash_toast, VaultFake::Toast);
vault_setup!(empty, VaultFake::Empty);
vault_setup!(import, VaultFake::Import);
vault_setup!(file_missing, VaultFake::FileMissing);
vault_setup!(approval, VaultFake::Approval);
vault_setup!(missing, VaultFake::Missing);
vault_setup!(damaged, VaultFake::Damaged);

fn settings_vault(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    settings(app, picks, VaultFake::Unlocked);
}

fn settings_hello(app: &mut SweepLoomApp, _: &egui::Context, picks: &mut TourPicks) {
    settings(app, picks, VaultFake::Hello);
}

/// Vault shots, in tour order.
pub(super) fn list() -> Vec<ShotSpec> {
    let v = Nav::Vault;
    vec![
        shot("vault-first-run", v, first_run, 1, true),
        shot("vault-locked", v, locked, 1, true),
        shot("vault-items", v, unlocked, 1, true),
        sized(
            shot("vault-items-wide", v, unlocked, 1, true),
            1600.0,
            1000.0,
        ),
        shot("vault-reveal", v, reveal, 1, true),
        shot("vault-edit", v, edit, 1, true),
        shot("vault-attention", v, attention, 1, true),
        shot("vault-trash-toast", v, trash_toast, 1, true),
        sized(shot("vault-min", v, unlocked, 1, true), 880.0, 600.0),
        shot("vault-empty", v, empty, 1, true),
        shot("vault-import", v, import, 1, true),
        shot("vault-file-missing", v, file_missing, 1, true),
        shot("vault-missing", v, missing, 1, true),
        shot("vault-damaged", v, damaged, 1, true),
        shot("vault-approval", v, approval, 1, false),
        shot("vault-hello", Nav::Settings, settings_hello, 1, false),
        shot("settings-vault", Nav::Settings, settings_vault, 1, true),
    ]
}
