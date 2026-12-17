//! Volumes: absent drives are Unreachable, never Missing or Deleted; relabels follow the serial.

use std::path::Path;

use crate::test_support::*;
use crate::{EventKind, MissingWhy, Registry, State, Why, observe};

const STICK: &str = "/media/u/stick";
const PROJ: &str = "/media/u/stick/work/proj";

fn on_stick() -> (Registry, u64) {
    let fake = Fake::new().mount("/", 1).mount(STICK, 7).project(PROJ);
    let mut reg = Registry::default();
    let key = register(
        &mut reg,
        found(PROJ, remote("h:o/proj"), &vol(STICK, 7)),
        0,
        &fake,
    );
    (reg, key)
}

#[test]
fn absent_usb_on_linux_is_unreachable_not_missing() {
    // Unplugged: /media/u remains, and its mount root resolves to `/`.
    let unplugged = Fake::new().mount("/", 1).plain("/media/u");
    let (mut reg, key) = on_stick();
    observe(&mut reg, refresh(D), &unplugged);
    assert_eq!(state(&reg, key), State::Unreachable(Why::DriveAbsent));
    // A complete walk of `/` and two months pass: still Unreachable, never Deleted.
    observe(
        &mut reg,
        obs(30 * D, vec![sub("/", 30 * D, true)], vec![]),
        &unplugged,
    );
    observe(
        &mut reg,
        obs(60 * D, vec![sub("/", 60 * D, true)], vec![]),
        &unplugged,
    );
    observe(&mut reg, refresh(200 * D), &unplugged);
    assert_eq!(state(&reg, key), State::Unreachable(Why::DriveAbsent));
    assert!(reg.get(key).unwrap().missing_since.is_none());
}

#[test]
fn an_empty_mount_point_left_behind_is_still_unreachable() {
    let unplugged = Fake::new().mount("/", 1).plain(STICK);
    let (mut reg, key) = on_stick();
    observe(&mut reg, refresh(D), &unplugged);
    assert_eq!(state(&reg, key), State::Unreachable(Why::DriveAbsent));
}

#[test]
fn another_volume_at_the_same_mount_root_is_unreachable() {
    let other = Fake::new().mount("/", 1).mount(STICK, 8).plain(STICK);
    let (mut reg, key) = on_stick();
    observe(&mut reg, refresh(D), &other);
    assert_eq!(state(&reg, key), State::Unreachable(Why::DriveAbsent));
}

#[test]
fn the_nearest_existing_ancestor_decides_when_the_volume_check_passes() {
    // A probe whose volume_state says Mounted, but the path's nearest ancestor is on `/`.
    struct Liar(Fake);
    impl crate::Probe for Liar {
        fn exists(&self, path: &Path) -> std::io::Result<bool> {
            self.0.exists(path)
        }
        fn is_project(&self, path: &Path) -> std::io::Result<bool> {
            self.0.is_project(path)
        }
        fn volume_of(&self, existing: &Path) -> Option<crate::VolumeHint> {
            self.0.volume_of(existing)
        }
        fn volume_state(&self, _: &crate::VolumeHint) -> crate::VolumeState {
            crate::VolumeState::Mounted
        }
    }
    let (mut reg, key) = on_stick();
    observe(
        &mut reg,
        refresh(D),
        &Liar(Fake::new().mount("/", 1).plain("/media/u")),
    );
    assert_eq!(state(&reg, key), State::Unreachable(Why::DriveAbsent));
}

#[test]
fn the_volume_coming_back_re_evaluates_the_project() {
    let unplugged = Fake::new().mount("/", 1);
    for (back, want) in [
        (
            Fake::new().mount("/", 1).mount(STICK, 7).project(PROJ),
            State::Present,
        ),
        (
            Fake::new().mount("/", 1).mount(STICK, 7),
            State::Missing(MissingWhy::Gone),
        ),
    ] {
        let (mut reg, key) = on_stick();
        observe(&mut reg, refresh(D), &unplugged);
        let out = observe(&mut reg, refresh(2 * D), &back);
        assert_eq!(state(&reg, key), want);
        let kind = &out.changes[0].kind;
        assert!(
            matches!(kind, EventKind::Back | EventKind::Missing),
            "{kind:?}"
        );
    }
}

#[test]
fn a_drive_letter_change_with_the_same_serial_is_a_relabel_not_a_move() {
    let (mut reg, key) = on_stick();
    let new_path = "/media/u/STICK1/work/proj";
    let now = Fake::new()
        .mount("/", 1)
        .mount("/media/u/STICK1", 7)
        .project(new_path);
    let f = found(new_path, remote("h:o/proj"), &vol("/media/u/STICK1", 7));
    let out = observe(
        &mut reg,
        obs(D, vec![sub("/media/u/STICK1", D, true)], vec![f]),
        &now,
    );
    let p = reg.get(key).unwrap();
    assert_eq!(reg.projects.len(), 1);
    assert_eq!(p.state, State::Present);
    assert_eq!(p.path, Path::new(new_path));
    assert_eq!(p.past_paths[0].path, Path::new(PROJ));
    assert!(matches!(out.changes[0].kind, EventKind::Relabeled { .. }));
    assert!(
        p.moved_from(D, 30).is_none(),
        "no Moved badge for a relabel"
    );
}

#[test]
fn a_relabel_needs_the_same_relative_path_and_an_absent_old_mount() {
    let (mut reg, _) = on_stick();
    let other_rel = "/media/u/STICK1/elsewhere/proj";
    let now = Fake::new()
        .mount("/", 1)
        .mount("/media/u/STICK1", 7)
        .project(other_rel);
    let f = found(
        other_rel,
        crate::Identity::default(),
        &vol("/media/u/STICK1", 7),
    );
    observe(&mut reg, obs(D, vec![], vec![f]), &now);
    assert_eq!(
        reg.projects.len(),
        2,
        "different relative path: a new project"
    );
    let (mut reg, _) = on_stick();
    let both = Fake::new()
        .mount("/", 1)
        .mount(STICK, 7)
        .mount("/media/u/B", 7);
    let f = found(
        "/media/u/B/work/proj",
        crate::Identity::default(),
        &vol("/media/u/B", 7),
    );
    observe(&mut reg, obs(D, vec![], vec![f]), &both.project(PROJ));
    assert_eq!(
        reg.projects.len(),
        2,
        "old mount still there: not a relabel"
    );
}

#[test]
fn an_unreachable_project_is_never_taken_over_by_a_copy_elsewhere() {
    let (mut reg, key) = on_stick();
    let unplugged = Fake::new().mount("/", 1).project("/home/u/proj");
    observe(&mut reg, refresh(D), &unplugged);
    let copy = found("/home/u/proj", remote("h:o/proj"), &vol("/", 1));
    observe(
        &mut reg,
        obs(D, vec![sub("/home/u", D, true)], vec![copy]),
        &unplugged,
    );
    assert_eq!(state(&reg, key), State::Unreachable(Why::DriveAbsent));
    assert_eq!(reg.get(key).unwrap().path, Path::new(PROJ));
    assert_eq!(reg.projects.len(), 2);
}
