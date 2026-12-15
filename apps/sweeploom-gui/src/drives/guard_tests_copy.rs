//! A stick that carries a drive's mark but another serial number is asked about, never trusted.

use sweeploom_devices::DeviceEvent;

use super::guard::Out;
use super::guard_tests::{KEY, Rig, rig_with, settings, usb};
use super::{Ask, DriveId};

fn id() -> DriveId {
    DriveId("d-1".into())
}

/// A rig whose drive has serial 7, with a copy (serial 99) plugged in and settled.
fn copy_rig() -> Rig {
    let mut rig = rig_with(settings());
    rig.plug(usb(KEY, 99, "COPY"), 0);
    rig.tick(3);
    rig
}

fn unplug(rig: &mut Rig, secs: u64) {
    rig.feed(DeviceEvent::Removed(KEY.into()), secs);
    rig.guard.drain();
}

#[test]
fn a_copy_with_another_serial_runs_nothing_and_arms_nothing_until_a_person_says_yes() {
    let mut rig = copy_rig();
    let row = rig.guard.snapshot().0[0].clone();
    assert!(row.present && !row.sure && row.attention);
    assert_eq!(row.ask, Some(Ask::SerialChanged));
    assert!(!rig.armed(0));
    let outs = rig.guard.drain();
    assert_eq!(
        Rig::runs(&outs),
        0,
        "no job, so nothing is written to the stick"
    );
    assert!(!outs.iter().any(|out| matches!(out, Out::Adopt(..))));
    rig.tick(60);
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    let note = rig.guard.snapshot().1[0].note.clone().unwrap();
    assert!(
        note.contains("looks like a copy of") && note.contains("Its serial number is different")
    );
}

#[test]
fn use_it_saves_the_new_serial_arms_the_drive_and_starts_the_run() {
    let mut rig = copy_rig();
    rig.guard.drain();
    rig.guard.confirm(&id(), rig.at(10));
    assert!(rig.armed(0));
    let outs = rig.guard.drain();
    assert_eq!(Rig::runs(&outs), 1);
    assert!(outs.contains(&Out::Adopt(id(), 99)));
    let key = &rig.guard.cfg.drives[0];
    assert_eq!((key.serial, key.serial_history.clone()), (99, vec![7]));
    assert_eq!(rig.guard.snapshot().0[0].ask, None);
}

#[test]
fn after_use_it_both_sticks_arrive_without_a_question() {
    let mut rig = copy_rig();
    rig.guard.confirm(&id(), rig.at(10));
    unplug(&mut rig, 20);
    rig.plug(usb(KEY, 99, "COPY"), 30);
    rig.tick(33);
    assert!(
        rig.armed(0) && rig.guard.snapshot().0[0].ask.is_none(),
        "the new serial is Exact"
    );
    unplug(&mut rig, 40);
    rig.plug(usb(KEY, 7, "BACKUP"), 50);
    rig.tick(53);
    assert!(
        rig.armed(0) && rig.guard.snapshot().0[0].ask.is_none(),
        "the old serial is in the history"
    );
    unplug(&mut rig, 60);
    rig.plug(usb(KEY, 5, "THIRD"), 70);
    rig.tick(73);
    assert!(!rig.armed(0), "a third serial is a new question");
    assert_eq!(rig.guard.snapshot().0[0].ask, Some(Ask::SerialChanged));
}

#[test]
fn not_this_drive_is_no_match_until_the_stick_is_plugged_in_again() {
    let mut rig = copy_rig();
    rig.guard.drain();
    rig.guard.decline(&id(), rig.at(5));
    let row = rig.guard.snapshot().0[0].clone();
    assert!(!row.present && row.ask.is_none() && !rig.armed(0));
    let cfg = rig.guard.cfg.clone();
    rig.guard.configure(cfg, rig.at(10));
    assert!(
        !rig.guard.snapshot().0[0].present,
        "a settings change does not ask again"
    );
    assert_eq!(Rig::runs(&rig.guard.drain()), 0);
    assert_eq!(rig.guard.cfg.drives[0].serial, 7, "nothing was saved");
    unplug(&mut rig, 20);
    rig.plug(usb(KEY, 99, "COPY"), 30);
    rig.tick(33);
    assert_eq!(
        rig.guard.snapshot().0[0].ask,
        Some(Ask::SerialChanged),
        "asked again on the next arrival"
    );
}

#[test]
fn use_this_drive_for_a_missing_mark_saves_no_serial() {
    let mut rig = rig_with(settings());
    rig.markers.lock().unwrap().remove(KEY);
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert_eq!(rig.guard.snapshot().0[0].ask, Some(Ask::MarkerMissing));
    rig.guard.drain();
    rig.guard.confirm(&id(), rig.at(10));
    let outs = rig.guard.drain();
    assert!(rig.armed(0) && !outs.iter().any(|out| matches!(out, Out::Adopt(..))));
}
