//! Guard tests for the lock decision: what a removal does and does not lock or clear.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use sweeploom_devices::DeviceEvent;
use sweeploom_devices::fake::stick;

use super::VaultSignal;
use super::guard::{Config, Out};
use super::guard_tests::{KEY, OTHER, armed_rig, rig_with, settings, usb};
use super::lock_rule::ArmSignal;
use super::state::Settings;
#[test]
fn locking_windows_or_sleeping_clears_the_vault_first_and_then_says_so() {
    let mut rig = armed_rig();
    rig.guard.drain();
    rig.feed(DeviceEvent::SessionLocked, 5);
    rig.feed(DeviceEvent::Suspend, 6);
    assert_eq!(rig.cleared.load(Ordering::SeqCst), 2);
    let signals: Vec<_> = rig
        .guard
        .drain()
        .into_iter()
        .filter_map(|o| if let Out::Vault(s) = o { Some(s) } else { None })
        .collect();
    assert_eq!(signals, vec![VaultSignal::OsLocked, VaultSignal::Sleep]);
    let off = Settings {
        vault_on_os_lock: false,
        ..settings()
    };
    let mut quiet = rig_with(off);
    quiet.feed(DeviceEvent::SessionLocked, 1);
    assert_eq!(
        quiet.cleared.load(Ordering::SeqCst),
        0,
        "the pref is respected"
    );
}

#[test]
fn a_card_reader_key_locks_on_the_media_event_and_reports_the_media_signal() {
    let mut card = stick(KEY, 7, "CARD");
    card.removable_media = true;
    let mut rig = rig_with(settings());
    rig.plug(card, 0);
    rig.tick(3);
    assert_eq!(rig.guard.snapshot().1[0].signal, ArmSignal::Media);
    rig.feed(DeviceEvent::MediaRemoved(KEY.into()), 20);
    assert_eq!(rig.locker.calls(), 1);
    let plain = armed_rig();
    assert_eq!(plain.guard.snapshot().1[0].signal, ArmSignal::Interface);
}

#[test]
fn test_mode_and_the_master_switch_never_reach_the_locker_but_test_mode_still_clears_the_vault() {
    let test = Settings {
        test_mode: true,
        ..settings()
    };
    let mut rig = rig_with(test);
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    rig.guard.drain();
    rig.feed(DeviceEvent::Removed(KEY.into()), 9);
    assert_eq!(rig.locker.calls(), 0);
    assert_eq!(rig.cleared.load(Ordering::SeqCst), 1);
    let outs = rig.guard.drain();
    assert!(
        outs.iter()
            .any(|o| matches!(o, Out::Notice(t) if t.starts_with("Test mode:")))
    );
    let off = Settings {
        master: false,
        ..settings()
    };
    let mut quiet = rig_with(off);
    quiet.plug(usb(KEY, 7, "KEY"), 0);
    quiet.tick(3);
    assert!(!quiet.armed(0));
    quiet.feed(DeviceEvent::Removed(KEY.into()), 9);
    assert_eq!(
        (quiet.locker.calls(), quiet.cleared.load(Ordering::SeqCst)),
        (0, 0)
    );
}

#[test]
fn safely_remove_resume_and_a_locked_session_each_skip_the_lock() {
    let skip = Settings {
        skip_safe_remove: true,
        ..settings()
    };
    let mut safe = rig_with(skip);
    safe.plug(usb(KEY, 7, "KEY"), 0);
    safe.tick(3);
    safe.feed(DeviceEvent::QueryRemove(KEY.into()), 10);
    safe.feed(DeviceEvent::Removed(KEY.into()), 12);
    assert_eq!(
        (safe.locker.calls(), safe.cleared.load(Ordering::SeqCst)),
        (0, 0)
    );

    let mut woke = armed_rig();
    woke.feed(DeviceEvent::Resume, 50);
    woke.feed(DeviceEvent::Removed(KEY.into()), 55);
    assert_eq!(woke.locker.calls(), 0, "USB re-enumeration after a resume");

    let mut locked = armed_rig();
    locked.feed(DeviceEvent::SessionLocked, 8);
    locked.feed(DeviceEvent::Removed(KEY.into()), 9);
    assert_eq!(
        locked.locker.calls(),
        0,
        "an already locked session only logs"
    );
    assert!(
        locked
            .guard
            .drain()
            .iter()
            .any(|o| matches!(o, Out::Log(l) if l.contains("skip")))
    );
}

#[test]
fn a_display_on_after_off_counts_as_a_resume_for_modern_standby() {
    let mut rig = armed_rig();
    rig.feed(DeviceEvent::DisplayOff, 30);
    rig.feed(DeviceEvent::DisplayOn, 40);
    rig.feed(DeviceEvent::Removed(KEY.into()), 45);
    assert_eq!(rig.locker.calls(), 0);
    let mut later = armed_rig();
    later.feed(DeviceEvent::DisplayOn, 30);
    later.feed(DeviceEvent::Removed(KEY.into()), 31);
    assert_eq!(
        later.locker.calls(),
        1,
        "an on without an off before it is not a wake-up"
    );
}

#[test]
fn the_vault_drive_going_away_clears_the_session_whatever_the_settings() {
    let mut rig = rig_with(Settings {
        master: false,
        ..settings()
    });
    rig.folders
        .lock()
        .unwrap()
        .insert(PathBuf::from("V:\\Vault"), OTHER.to_owned());
    let cfg = Config {
        vault_folder: Some(PathBuf::from("V:\\Vault")),
        ..rig.guard.cfg.clone()
    };
    rig.guard.configure(cfg, rig.at(1));
    rig.source.add_volume(usb(OTHER, 99, "VAULT"));
    rig.feed(DeviceEvent::Removed(OTHER.into()), 5);
    assert_eq!(rig.cleared.load(Ordering::SeqCst), 1);
    assert!(
        rig.guard
            .drain()
            .contains(&Out::Vault(VaultSignal::VolumeRemoved(OTHER.into())))
    );
    assert_eq!(rig.locker.calls(), 0);
}
