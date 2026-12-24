//! Tests of the screen state.

use super::*;
use crate::screens::vault::api::Fail;
use crate::screens::vault::jobs::Done;

#[test]
fn a_test_screen_is_loaded_idle_and_without_a_vault() {
    let screen = VaultScreen::for_tests();
    assert_eq!(screen.status(), VaultStatus::NoVault);
    assert!(!screen.busy() && !screen.watch && !screen.blocks_shortcuts());
}

#[test]
fn status_follows_the_folder_the_probe_and_the_session() {
    let mut screen = VaultScreen::for_tests();
    screen.folder = "D:\\Vault".to_owned();
    assert_eq!(screen.status(), VaultStatus::Locked);
    screen.probe = Probe::NoFile;
    assert_eq!(screen.status(), VaultStatus::FileMissing);
    screen.probe = Probe::Missing;
    assert_eq!(screen.status(), VaultStatus::Missing);
    screen.unreadable = Some(UnreadableKind::Newer);
    assert_eq!(
        screen.status(),
        VaultStatus::Unreadable(UnreadableKind::Newer)
    );
    screen.unlocked = true;
    assert!(matches!(screen.status(), VaultStatus::Unlocked { .. }));
}

#[test]
fn locking_a_locked_vault_says_nothing_and_locking_forgets_the_items() {
    let mut screen = VaultScreen::for_tests();
    screen.lock_now(LockReason::User);
    assert!(screen.lock_note.is_none());
    screen.unlocked = true;
    screen.data.selected = Some("a".into());
    screen.lock_now(LockReason::Idle);
    assert!(!screen.unlocked && screen.data.selected.is_none());
    assert!(screen.lock_note.as_deref().unwrap().contains("idle"));
}


#[test]
fn vault_initial_load_waits_before_offering_create() {
    let screen = VaultScreen::default();
    assert!(!screen.settled);
    assert_eq!(screen.status(), VaultStatus::Loading);
}

#[test]
fn vault_initial_load_result_settles_the_screen() {
    let mut screen = VaultScreen::default();
    screen.apply(
        &eframe::egui::Context::default(),
        Done::Loaded {
            folder: None,
            probe: Probe::Present,
            session: None,
            pins: Vec::new(),
            slot: false,
            candidates: Vec::new(),
            old: None,
        },
    );
    assert!(screen.settled);
    assert_eq!(screen.status(), VaultStatus::NoVault);
}

#[test]
fn vault_initial_load_failure_keeps_loading_and_shows_an_error() {
    let mut screen = VaultScreen::default();
    screen.apply(
        &eframe::egui::Context::default(),
        Done::Failed {
            label: "load",
            fail: Fail::other("temporarily unavailable"),
        },
    );
    assert!(screen.error.is_some());
    assert_eq!(screen.status(), VaultStatus::Loading);
}

#[test]
fn vault_background_load_failure_preserves_an_open_vault() {
    let mut screen = VaultScreen::for_tests();
    screen.unlocked = true;
    screen.folder = "D:\\Vault".to_owned();
    screen.apply(
        &eframe::egui::Context::default(),
        Done::Failed {
            label: "load",
            fail: Fail::other("temporarily unavailable"),
        },
    );
    assert!(screen.unlocked);
    assert_eq!(screen.folder, "D:\\Vault");
    assert!(screen.error.is_some());
}
