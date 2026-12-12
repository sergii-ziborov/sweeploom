//! Guard tests for auto-start, the queue, BitLocker, identity and configuration changes.

use sweeploom_devices::DeviceEvent;

use super::guard::Out;
use super::guard_tests::{KEY, OTHER, Rig, drive, rig, rig_with, settings, usb};
use super::lock_rule::ArmSignal;
use super::state::{RunStatus, Settings};
use super::{DriveId, RowState};

fn run_ids(outs: &[Out]) -> Vec<String> {
    outs.iter()
        .filter_map(|o| {
            if let Out::Run(r) = o {
                Some(r.drive.0.clone())
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn an_auto_run_never_starts_while_windows_is_locked_and_starts_after_the_unlock() {
    let mut rig = rig_with(settings());
    rig.feed(DeviceEvent::SessionLocked, 1);
    rig.plug(usb(KEY, 7, "KEY"), 2);
    rig.tick(5);
    assert!(rig.armed(0), "arming does not wait for the unlock");
    assert_eq!(rig.state(0), RowState::Queued);
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    rig.feed(DeviceEvent::SessionUnlocked, 60);
    assert_eq!(run_ids(&rig.guard.drain()), vec!["d-1"]);
    assert_eq!(rig.state(0), RowState::Running { pct: 0 });
}

#[test]
fn a_run_that_is_already_running_is_not_stopped_when_windows_locks() {
    let mut rig = rig_with(settings());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert_eq!(Rig::runs(&rig.guard.drain()), 1);
    rig.feed(DeviceEvent::SessionLocked, 10);
    assert_eq!(rig.state(0), RowState::Running { pct: 0 });
    rig.guard
        .run_status(&DriveId("d-1".into()), RunStatus::Running(40), rig.at(11));
    assert_eq!(rig.state(0), RowState::Running { pct: 40 });
}

#[test]
fn a_drive_present_at_start_is_armed_at_once_and_syncs_after_the_30_second_grace() {
    let mut rig = rig(vec![drive("d-1", 7)], settings(), vec![usb(KEY, 7, "KEY")]);
    assert!(
        rig.armed(0),
        "no 3-second settle for a drive that was already there"
    );
    assert_eq!(rig.state(0), RowState::Queued);
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    assert_eq!(rig.guard.next_deadline(rig.at(0)), Some(rig.at(30)));
    rig.tick(29);
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    rig.tick(30);
    assert_eq!(run_ids(&rig.guard.drain()), vec!["d-1"]);
}

#[test]
fn it_runs_at_most_once_per_arrival_and_a_quick_reinsert_after_done_does_not_run_again() {
    let mut rig = rig_with(settings());
    let id = DriveId("d-1".into());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert_eq!(Rig::runs(&rig.guard.drain()), 1);
    rig.guard
        .run_status(&id, RunStatus::Finished { done: true }, rig.at(20));
    rig.feed(DeviceEvent::Removed(KEY.into()), 100);
    rig.plug(usb(KEY, 7, "KEY"), 130);
    rig.tick(133);
    assert_eq!(
        Rig::runs(&rig.guard.drain()),
        0,
        "back within 60 s of a Done run"
    );
    rig.feed(DeviceEvent::Removed(KEY.into()), 140);
    rig.plug(usb(KEY, 7, "KEY"), 300);
    rig.tick(303);
    assert_eq!(
        Rig::runs(&rig.guard.drain()),
        1,
        "a later arrival runs again"
    );
}

#[test]
fn a_quick_reinsert_after_a_run_that_did_not_finish_done_runs_again() {
    let mut rig = rig_with(settings());
    let id = DriveId("d-1".into());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    rig.guard.drain();
    rig.guard
        .run_status(&id, RunStatus::Finished { done: false }, rig.at(5));
    rig.feed(DeviceEvent::Removed(KEY.into()), 100);
    rig.plug(usb(KEY, 7, "KEY"), 110);
    rig.tick(113);
    assert_eq!(Rig::runs(&rig.guard.drain()), 1);
}

#[test]
fn one_run_at_a_time_in_arrival_order_and_sync_now_goes_first() {
    let mut second = drive("d-2", 8);
    second.marker = "ffffffff-0000-4000-8000-000000000000".into();
    let mut rig = rig(vec![drive("d-1", 7), second], settings(), Vec::new());
    rig.markers.lock().unwrap().insert(
        OTHER.to_owned(),
        "ffffffff-0000-4000-8000-000000000000".into(),
    );
    rig.plug(usb(KEY, 7, "ONE"), 0);
    rig.plug(usb(OTHER, 8, "TWO"), 1);
    rig.tick(4);
    assert_eq!(
        run_ids(&rig.guard.drain()),
        vec!["d-1"],
        "the second waits for the first"
    );
    assert_eq!(rig.state(1), RowState::Queued);
    rig.guard.run_status(
        &DriveId("d-1".into()),
        RunStatus::Finished { done: true },
        rig.at(9),
    );
    assert_eq!(run_ids(&rig.guard.drain()), vec!["d-2"]);
    rig.guard.run_status(
        &DriveId("d-2".into()),
        RunStatus::Finished { done: true },
        rig.at(12),
    );
    rig.guard.sync_now(Some(&DriveId("d-2".into())), rig.at(13));
    assert_eq!(
        run_ids(&rig.guard.drain()),
        vec!["d-2"],
        "Sync now starts a manual run"
    );
    rig.guard
        .run_status(&DriveId("d-2".into()), RunStatus::NeedsReview, rig.at(14));
    assert_eq!(rig.state(1), RowState::NeedsReview);
    assert!(rig.guard.snapshot().0[1].attention);
}

#[test]
fn a_pin_sync_on_the_volume_holds_the_run_back() {
    let mut rig = rig_with(settings());
    rig.guard.set_busy(KEY, true, rig.at(0));
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    rig.guard.set_busy(KEY, false, rig.at(5));
    assert_eq!(Rig::runs(&rig.guard.drain()), 1);
}

#[test]
fn a_bitlocker_volume_is_locked_rechecked_every_5_seconds_and_found_when_unlocked() {
    let mut rig = rig_with(settings());
    let mut locked = usb(KEY, 7, "KEY");
    (locked.locked, locked.serial) = (true, None);
    rig.plug(locked, 0);
    rig.tick(3);
    assert_eq!(rig.state(0), RowState::Locked);
    assert!(!rig.armed(0));
    assert_eq!(rig.guard.next_deadline(rig.at(3)), Some(rig.at(8)));
    rig.source.add_volume(usb(KEY, 7, "KEY"));
    rig.tick(8);
    assert!(matches!(
        rig.state(0),
        RowState::Idle { .. } | RowState::Running { .. }
    ));
    assert!(rig.armed(0));
}

#[test]
fn a_bitlocker_volume_is_given_up_after_ten_minutes() {
    let mut rig = rig_with(settings());
    let mut locked = usb(KEY, 7, "KEY");
    (locked.locked, locked.serial) = (true, None);
    rig.plug(locked, 0);
    for secs in (3..=603).step_by(5) {
        rig.tick(secs);
    }
    assert_eq!(
        rig.guard.next_deadline(rig.at(603)),
        None,
        "no timer runs for ever"
    );
    assert_eq!(rig.state(0), RowState::Locked);
}

#[test]
fn the_wrong_marker_is_not_the_drive_and_a_missing_one_asks_before_anything_runs() {
    let mut rig = rig_with(settings());
    rig.markers.lock().unwrap().insert(
        KEY.to_owned(),
        "00000000-0000-4000-8000-000000000000".into(),
    );
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert_eq!(
        rig.state(0),
        RowState::Absent,
        "a different drive with the same serial"
    );
    rig.feed(DeviceEvent::Removed(KEY.into()), 10);
    rig.markers.lock().unwrap().remove(KEY);
    rig.plug(usb(KEY, 7, "KEY"), 20);
    rig.tick(23);
    assert!(!rig.armed(0) && rig.guard.snapshot().0[0].attention);
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    rig.guard.confirm(&DriveId("d-1".into()), rig.at(30));
    assert!(rig.armed(0));
    assert_eq!(Rig::runs(&rig.guard.drain()), 1);
}

#[test]
fn a_key_only_drive_is_armed_by_serial_size_and_file_system() {
    let mut key = drive("d-1", 7);
    (key.serial_only, key.marker) = (true, String::new());
    let mut rig = rig(vec![key], settings(), Vec::new());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert!(rig.armed(0));
    let note = rig.guard.snapshot().1[0].note.clone().unwrap();
    assert!(note.contains("serial number only"));
}

#[test]
fn changing_the_settings_arms_and_disarms_and_registers_exactly_the_armed_volumes() {
    let mut off = drive("d-1", 7);
    off.lock_on_removal = false;
    let mut rig = rig(vec![off.clone()], settings(), Vec::new());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert!(!rig.armed(0) && rig.source.watched().is_empty());
    let mut cfg = rig.guard.cfg.clone();
    cfg.drives[0].lock_on_removal = true;
    rig.guard.configure(cfg.clone(), rig.at(5));
    assert!(rig.armed(0));
    assert_eq!(rig.source.watched(), vec![KEY.to_owned()]);
    cfg.settings = Settings {
        master: false,
        ..cfg.settings
    };
    rig.guard.configure(cfg, rig.at(6));
    assert!(!rig.armed(0) && rig.source.watched().is_empty());
}

#[test]
fn a_drive_that_joins_the_configuration_while_plugged_in_is_found_without_a_new_arrival() {
    let mut rig = rig(Vec::new(), settings(), Vec::new());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    let mut cfg = rig.guard.cfg.clone();
    cfg.drives.push(drive("d-1", 7));
    rig.guard.configure(cfg, rig.at(10));
    assert!(rig.armed(0));
    assert_eq!(rig.guard.snapshot().1[0].signal, ArmSignal::Interface);
}
