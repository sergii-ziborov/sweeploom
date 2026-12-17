//! Moves: automatic re-link only for a unique strong match inside the window.

use std::path::{Path, PathBuf};

use crate::test_support::*;
use crate::{EventKind, Found, Identity, Kind, MissingWhy, Registry, State, observe};

const OLD: &str = "/w/old/app";
const NEW: &str = "/w/new/app";

fn root() -> crate::VolumeHint {
    vol("/", 1)
}

/// `OLD` registered at day 0 with `id`, then moved to `NEW`, found by one walk of `/w` at `at`.
fn move_with(id: Identity, new_id: Identity, at: u64) -> (Registry, u64, crate::Outcome) {
    let mut reg = Registry::default();
    let key = register(
        &mut reg,
        found(OLD, id, &root()),
        0,
        &Fake::new().mount("/", 1).project(OLD),
    );
    let after = Fake::new().mount("/", 1).project(NEW);
    let out = observe(
        &mut reg,
        obs(
            at,
            vec![sub("/w", at, true)],
            vec![found(NEW, new_id, &root())],
        ),
        &after,
    );
    (reg, key, out)
}

#[test]
fn a_unique_remote_match_is_moved_with_the_same_key() {
    let (reg, key, out) = move_with(remote("git@h:o/app.git"), remote("https://h/o/app"), D);
    let p = reg.get(key).unwrap();
    assert_eq!(reg.projects.len(), 1);
    assert_eq!(
        (p.path.as_path(), p.state),
        (Path::new(NEW), State::Present)
    );
    assert_eq!(p.past_paths[0].path, Path::new(OLD));
    assert_eq!(p.first_seen, 0);
    assert!(
        out.changes
            .iter()
            .any(|c| c.kind == EventKind::Moved { from: OLD.into() })
    );
    assert_eq!(p.moved_from(D + 29 * D, 30), Some(Path::new(OLD)));
    assert_eq!(p.moved_from(D + 30 * D, 30), None, "badge expires");
}

#[test]
fn identity_table() {
    let rows: Vec<(&str, Identity, Identity, bool)> = vec![
        (
            "same remote",
            remote("h:o/a"),
            remote("ssh://git@h:22/o/a.git"),
            true,
        ),
        (
            "fork: other remote, same root",
            fork("o", "R"),
            fork("me", "R"),
            false,
        ),
        (
            "remote vs none, same root",
            fork("o", "R"),
            rootless("R"),
            false,
        ),
        (
            "no remote, same root commit",
            rootless("R"),
            rootless("R"),
            true,
        ),
        (
            "no remote, other root commit",
            rootless("R"),
            rootless("S"),
            false,
        ),
        (
            "no remote, no root (shallow)",
            Identity::default(),
            Identity::default(),
            false,
        ),
    ];
    for (what, old, new, linked) in rows {
        let (reg, key, _) = move_with(old, new, D);
        assert_eq!(
            reg.get(key).unwrap().path == Path::new(NEW),
            linked,
            "{what}"
        );
        assert_eq!(reg.projects.len(), if linked { 1 } else { 2 }, "{what}");
    }
}

fn fork(owner: &str, root: &str) -> Identity {
    Identity {
        root_commit: Some(root.to_owned()),
        ..remote(&format!("https://h/{owner}/a"))
    }
}

#[test]
fn a_fresh_clone_weeks_later_never_adopts_a_missing_project() {
    let mut reg = Registry::default();
    let key = register(
        &mut reg,
        found(OLD, remote("h:o/app"), &root()),
        0,
        &Fake::new().mount("/", 1).project(OLD),
    );
    observe(&mut reg, refresh(D), &Fake::new().mount("/", 1));
    let later = Fake::new().mount("/", 1).project(NEW);
    observe(
        &mut reg,
        obs(
            21 * D,
            vec![sub("/w", 21 * D, false)],
            vec![found(NEW, remote("h:o/app"), &root())],
        ),
        &later,
    );
    assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
    let clone = reg.by_path(Path::new(NEW)).unwrap().key;
    assert_ne!(clone, key);
    assert_eq!(
        reg.get(key).unwrap().suggest,
        vec![clone],
        "offered for a manual re-link"
    );
}

#[test]
fn within_the_window_a_later_discovery_still_links() {
    let mut reg = Registry::default();
    let key = register(
        &mut reg,
        found(OLD, remote("h:o/app"), &root()),
        0,
        &Fake::new().mount("/", 1).project(OLD),
    );
    observe(&mut reg, refresh(D), &Fake::new().mount("/", 1));
    let later = Fake::new().mount("/", 1).project(NEW);
    observe(
        &mut reg,
        obs(8 * D, vec![], vec![found(NEW, remote("h:o/app"), &root())]),
        &later,
    );
    assert_eq!(reg.get(key).unwrap().path, Path::new(NEW));
}

#[test]
fn ambiguous_matches_stay_missing_with_suggestions() {
    // Two Missing clones of one remote, one new clone found.
    let mut reg = Registry::default();
    let both = Fake::new()
        .mount("/", 1)
        .project(OLD)
        .project("/w/old2/app");
    let a = register(&mut reg, found(OLD, remote("h:o/app"), &root()), 0, &both);
    let b = register(
        &mut reg,
        found("/w/old2/app", remote("h:o/app"), &root()),
        0,
        &both,
    );
    let after = Fake::new().mount("/", 1).project(NEW);
    observe(
        &mut reg,
        obs(
            D,
            vec![sub("/w", D, true)],
            vec![found(NEW, remote("h:o/app"), &root())],
        ),
        &after,
    );
    let new = reg.by_path(Path::new(NEW)).unwrap().key;
    for key in [a, b] {
        assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
        assert_eq!(reg.get(key).unwrap().suggest, vec![new]);
    }
    // One Missing entry, two new clones found.
    let mut reg = Registry::default();
    let a = register(
        &mut reg,
        found(OLD, remote("h:o/app"), &root()),
        0,
        &Fake::new().mount("/", 1).project(OLD),
    );
    let after = Fake::new().mount("/", 1).project(NEW).project("/w/x/app");
    let two = vec![
        found(NEW, remote("h:o/app"), &root()),
        found("/w/x/app", remote("h:o/app"), &root()),
    ];
    observe(&mut reg, obs(D, vec![sub("/w", D, true)], two), &after);
    assert_eq!(state(&reg, a), State::Missing(MissingWhy::Gone));
    assert_eq!(reg.get(a).unwrap().suggest.len(), 2);
}

#[test]
fn a_project_already_present_never_takes_over_a_missing_one() {
    let mut reg = Registry::default();
    let both = Fake::new().mount("/", 1).project(OLD).project(NEW);
    let a = register(&mut reg, found(OLD, remote("h:o/app"), &root()), 0, &both);
    let b = register(&mut reg, found(NEW, remote("h:o/app"), &root()), 0, &both);
    observe(&mut reg, refresh(D / 2), &both);
    observe(
        &mut reg,
        refresh(D),
        &Fake::new().mount("/", 1).project(NEW),
    );
    observe(
        &mut reg,
        obs(D, vec![], vec![found(NEW, remote("h:o/app"), &root())]),
        &Fake::new().mount("/", 1).project(NEW),
    );
    assert_eq!(state(&reg, a), State::Missing(MissingWhy::Gone));
    assert_eq!(state(&reg, b), State::Present);
    assert!(
        reg.get(a).unwrap().suggest.is_empty(),
        "b existed before a was last seen"
    );
}

#[test]
fn a_manifest_fingerprint_only_suggests() {
    let plain = |path: &str| Found {
        path: PathBuf::from(path),
        name: Some("app".into()),
        kinds: vec![Kind::Npm],
        identity: Some(Identity {
            manifest_fp: Some(42),
            ..Identity::default()
        }),
        volume: Some(root()),
        ..Found::default()
    };
    let mut reg = Registry::default();
    let a = register(
        &mut reg,
        plain(OLD),
        0,
        &Fake::new().mount("/", 1).project(OLD),
    );
    observe(
        &mut reg,
        obs(D, vec![sub("/w", D, true)], vec![plain(NEW)]),
        &Fake::new().mount("/", 1).project(NEW),
    );
    let new = reg.by_path(Path::new(NEW)).unwrap().key;
    assert_eq!(state(&reg, a), State::Missing(MissingWhy::Gone));
    assert_eq!(reg.get(a).unwrap().suggest, vec![new]);
}

#[test]
fn a_deleted_entry_inside_the_window_is_still_linked() {
    let mut reg = Registry::default();
    let key = register(
        &mut reg,
        found(OLD, remote("h:o/app"), &root()),
        0,
        &Fake::new().mount("/", 1).project(OLD),
    );
    let gone = Fake::new().mount("/", 1);
    observe(&mut reg, refresh(D), &gone);
    observe(
        &mut reg,
        obs(2 * D, vec![sub("/", 2 * D, true)], vec![]),
        &gone,
    );
    assert_eq!(state(&reg, key), State::Deleted);
    let later = Fake::new().mount("/", 1).project(NEW);
    observe(
        &mut reg,
        obs(3 * D, vec![], vec![found(NEW, remote("h:o/app"), &root())]),
        &later,
    );
    assert_eq!((state(&reg, key), reg.projects.len()), (State::Present, 1));
}

#[test]
fn a_moved_project_found_in_the_same_complete_walk_is_never_deleted() {
    let (reg, key, out) = move_with(remote("h:o/app"), remote("h:o/app"), 5 * D);
    assert_eq!(state(&reg, key), State::Present);
    assert!(!out.changes.iter().any(|c| c.kind == EventKind::Deleted));
}
