//! The strip of old vault copies is asked for once per arrival of a sure drive, jobs or not, and
//! never for a stick that waits for a person. "Not this drive" frees the drive for the real stick.

use sweeploom_devices::DeviceEvent;

use super::guard::Out;
use super::guard_tests::{KEY, MARKER, OTHER, Rig, drive, rig, rig_with, settings, usb};
use super::{Ask, DriveId};

fn id() -> DriveId {
    DriveId("d-1".into())
}

fn strips(outs: &[Out]) -> Vec<(DriveId, String)> {
    outs.iter()
        .filter_map(|out| match out {
            Out::Strip(id, guid) => Some((id.clone(), guid.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_sure_arrival_asks_for_one_strip_even_without_jobs_or_auto_start() {
    let mut key = drive("d-1", 7);
    (key.has_jobs, key.auto_start) = (false, false);
    let mut rig = rig(vec![key], settings(), Vec::new());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    let outs = rig.guard.drain();
    assert_eq!(strips(&outs), [(id(), KEY.to_owned())]);
    assert_eq!(Rig::runs(&outs), 0, "no job runs");
    rig.tick(30);
    let cfg = rig.guard.cfg.clone();
    rig.guard.configure(cfg, rig.at(31));
    assert!(strips(&rig.guard.drain()).is_empty(), "once per arrival");
    rig.feed(DeviceEvent::Removed(KEY.into()), 40);
    rig.plug(usb(KEY, 7, "KEY"), 50);
    rig.tick(53);
    assert_eq!(strips(&rig.guard.drain()).len(), 1, "the next arrival");
}

#[test]
fn a_copy_that_waits_for_a_person_is_stripped_only_after_use_it() {
    let mut rig = rig_with(settings());
    rig.plug(usb(KEY, 99, "COPY"), 0);
    rig.tick(3);
    rig.tick(60);
    assert!(strips(&rig.guard.drain()).is_empty(), "nothing is written");
    rig.guard.confirm(&id(), rig.at(61));
    assert_eq!(strips(&rig.guard.drain()), [(id(), KEY.to_owned())]);
}

#[test]
fn a_stick_without_the_mark_is_never_stripped_while_it_asks() {
    let mut rig = rig_with(settings());
    rig.markers.lock().unwrap().remove(KEY);
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    assert_eq!(rig.guard.snapshot().0[0].ask, Some(Ask::MarkerMissing));
    assert!(strips(&rig.guard.drain()).is_empty());
}

#[test]
fn not_this_drive_binds_the_real_stick_that_is_plugged_in_too() {
    let mut rig = rig_with(settings());
    rig.markers
        .lock()
        .unwrap()
        .insert(OTHER.to_owned(), MARKER.to_owned());
    // The copy came first and took the drive's row; the real stick waits unbound.
    rig.plug(usb(KEY, 99, "COPY"), 0);
    rig.tick(3);
    rig.plug(usb(OTHER, 7, "BACKUP"), 5);
    rig.tick(8);
    assert_eq!(rig.guard.snapshot().0[0].ask, Some(Ask::SerialChanged));
    assert!(!rig.armed(0));
    rig.guard.drain();
    rig.guard.decline(&id(), rig.at(10));
    let row = rig.guard.snapshot().0[0].clone();
    assert!(row.present && row.sure && row.ask.is_none(), "{row:?}");
    assert!(rig.armed(0), "lock on removal is armed for the real stick");
    assert_eq!(rig.source.watched(), vec![OTHER.to_owned()]);
    let detail = rig.guard.snapshot().1[0].guid_path.clone();
    assert_eq!(detail.as_deref(), Some(OTHER));
    let outs = rig.guard.drain();
    assert_eq!(Rig::runs(&outs), 1, "its auto run starts");
    assert_eq!(strips(&outs), [(id(), OTHER.to_owned())]);
    // The declined copy stays unmatched while it is plugged in.
    let cfg = rig.guard.cfg.clone();
    rig.guard.configure(cfg, rig.at(20));
    assert_eq!(rig.guard.snapshot().1[0].guid_path.as_deref(), Some(OTHER));
}
