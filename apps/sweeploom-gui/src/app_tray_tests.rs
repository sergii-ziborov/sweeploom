use std::time::Duration;

use super::*;
use crate::screens::UnreadableKind;

fn full() -> TrayParts {
    let mut parts = TrayParts::default();
    parts.set_meter(Some("12%  9.4 GB".into()));
    parts.set_watch_new(2);
    parts.set_sync(Some("Syncing Backup-64 42%".into()));
    parts.set_vault(Some(false));
    parts.set_fill_hotkey(Some("Ctrl+Alt+P".into()));
    parts
}

#[test]
fn the_tooltip_joins_every_part_in_one_order() {
    assert_eq!(compose_tooltip(&TrayParts::default()), "SweepLoom");
    assert_eq!(
        compose_tooltip(&full()),
        "SweepLoom · 12%  9.4 GB · 2 new Watch alerts · Syncing Backup-64 42% · Vault locked · Quick Fill: Ctrl+Alt+P"
    );
    let mut one = TrayParts::default();
    one.set_watch_new(1);
    one.set_vault(Some(true));
    assert_eq!(
        compose_tooltip(&one),
        "SweepLoom · 1 new Watch alert · Vault unlocked"
    );
}

#[test]
fn each_writer_changes_only_its_own_part_of_the_text() {
    let base = full();
    let line = |parts: &TrayParts| compose_tooltip(parts);
    let mut meter = base.clone();
    meter.set_meter(Some("55%  1.0 GB".into()));
    assert_eq!(
        line(&meter).replace("55%  1.0 GB", "12%  9.4 GB"),
        line(&base)
    );
    let mut watch = base.clone();
    watch.set_watch_new(0);
    assert_eq!(
        line(&watch),
        line(&base).replace(" · 2 new Watch alerts", "")
    );
    let mut sync = base.clone();
    sync.set_sync(None);
    assert_eq!(
        line(&sync),
        line(&base).replace(" · Syncing Backup-64 42%", "")
    );
    let mut hotkey = base.clone();
    hotkey.set_fill_hotkey(None);
    assert_eq!(
        line(&hotkey),
        line(&base).replace(" · Quick Fill: Ctrl+Alt+P", "")
    );
}

#[test]
fn the_tooltip_is_cut_to_127_characters() {
    let mut parts = full();
    parts.set_sync(Some("é".repeat(300)));
    let text = compose_tooltip(&parts);
    assert_eq!(text.chars().count(), 127);
    assert!(text.starts_with("SweepLoom · 12%"));
}

#[test]
fn the_vault_flag_follows_the_status() {
    assert_eq!(vault_flag(VaultStatus::NoVault), None);
    assert_eq!(
        vault_flag(VaultStatus::Unlocked { locks_in: None }),
        Some(true)
    );
    for locked in [
        VaultStatus::Locked,
        VaultStatus::Unlocking,
        VaultStatus::Missing,
        VaultStatus::FileMissing,
        VaultStatus::Unreadable(UnreadableKind::Newer),
    ] {
        assert_eq!(vault_flag(locked), Some(false));
    }
}

#[test]
fn the_meter_title_is_the_cpu_share_then_the_memory() {
    assert_eq!(meter_title(12.4, 0), "12%  0 KB");
}

#[test]
fn taskbar_restore_wakes_after_hide_settles() {
    assert!(!should_wake(Some(false), Duration::from_millis(50)));
    assert!(should_wake(Some(false), Duration::from_millis(250)));
    assert!(!should_wake(Some(true), Duration::from_secs(5)));
    assert!(!should_wake(None, Duration::from_secs(5)));
}
