//! Tests of the screen state.

use super::*;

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
