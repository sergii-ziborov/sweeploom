//! State-machine transitions on one volume.

use std::path::PathBuf;

use crate::test_support::*;
use crate::{EventKind, Found, MissingWhy, Registry, State, Why, observe};

const P: &str = "/w/p";

/// One project registered at day 0 on volume `/` (serial 1).
fn setup(fake: &Fake) -> (Registry, u64) {
    let mut reg = Registry::default();
    let key = register(
        &mut reg,
        found(P, remote("https://h/o/p"), &vol("/", 1)),
        0,
        fake,
    );
    (reg, key)
}

fn base() -> Fake {
    Fake::new().mount("/", 1)
}

#[test]
fn a_new_project_is_present_with_a_found_event() {
    let fake = base().project(P);
    let mut reg = Registry::default();
    let out = observe(
        &mut reg,
        obs(5, vec![], vec![found(P, remote("h:o/p"), &vol("/", 1))]),
        &fake,
    );
    let p = reg.by_path(std::path::Path::new(P)).unwrap();
    assert_eq!(p.state, State::Present);
    assert_eq!((p.first_seen, p.last_seen, p.state_since), (5, 5, 5));
    assert_eq!(p.name, "p");
    assert_eq!(out.changes.len(), 1);
    assert_eq!(out.changes[0].kind, EventKind::Found);
}

/// Every examine outcome from Present: (what the disk shows, expected state).
#[test]
fn refresh_table_from_present() {
    let rows: Vec<(&str, Fake, State)> = vec![
        ("still a project", base().project(P), State::Present),
        (
            "gone, volume mounted",
            base().plain("/w"),
            State::Missing(MissingWhy::Gone),
        ),
        (
            "no marker left",
            base().plain(P),
            State::Missing(MissingWhy::NotAProject),
        ),
        (
            "access denied",
            base().project(P).denied(P),
            State::Unreachable(Why::NoAccess),
        ),
        (
            "volume unknown",
            base().plain("/w").volumes_unknown(),
            State::Present,
        ),
    ];
    for (what, fake, want) in rows {
        let (mut reg, key) = setup(&base().project(P));
        observe(&mut reg, refresh(10 * D), &fake);
        assert_eq!(state(&reg, key), want, "{what}");
    }
}

#[test]
fn incomplete_scan_absence_never_yields_missing() {
    let fake = base().project(P).project("/w/q");
    let (mut reg, key) = setup(&fake);
    let q = Found {
        path: PathBuf::from("/w/q"),
        ..Found::default()
    };
    for complete in [false, true] {
        observe(
            &mut reg,
            obs(D, vec![sub("/w", D, complete)], vec![q.clone()]),
            &fake,
        );
        assert_eq!(state(&reg, key), State::Present, "complete={complete}");
    }
}

#[test]
fn missing_needs_a_failed_stat_of_the_path_itself() {
    let fake = base().plain("/w");
    let (mut reg, key) = setup(&base().project(P));
    observe(&mut reg, obs(D, vec![sub("/w", D, false)], vec![]), &fake);
    assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
    let p = reg.get(key).unwrap();
    assert_eq!(
        (p.state_since, p.missing_since, p.last_seen),
        (D, Some(D), 0)
    );
}

#[test]
fn projects_outside_the_observed_subtrees_are_not_examined() {
    let (mut reg, key) = setup(&base().project(P));
    observe(
        &mut reg,
        obs(D, vec![sub("/other", D, true)], vec![]),
        &base(),
    );
    assert_eq!(state(&reg, key), State::Present);
}

#[test]
fn missing_comes_back_by_refresh_or_by_being_found() {
    let (mut reg, key) = setup(&base().project(P));
    observe(&mut reg, refresh(D), &base());
    observe(&mut reg, refresh(2 * D), &base().project(P));
    assert_eq!(state(&reg, key), State::Present);
    let p = reg.get(key).unwrap();
    assert_eq!((p.missing_since, p.last_seen), (None, 2 * D));
    observe(&mut reg, refresh(3 * D), &base());
    let out = observe(
        &mut reg,
        obs(4 * D, vec![], vec![found(P, remote("h:o/p"), &vol("/", 1))]),
        &base(),
    );
    assert_eq!(state(&reg, key), State::Present);
    assert_eq!(out.changes[0].kind, EventKind::Back);
}

#[test]
fn a_complete_subtree_after_missing_confirms_deleted() {
    let (mut reg, key) = setup(&base().project(P));
    let gone = base().plain("/w");
    // The pass that finds it Missing never deletes it.
    observe(&mut reg, obs(D, vec![sub("/w", D, true)], vec![]), &gone);
    assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
    // Incomplete, or not holding the path: still Missing.
    observe(
        &mut reg,
        obs(2 * D, vec![sub("/w", 2 * D, false)], vec![]),
        &gone,
    );
    observe(
        &mut reg,
        obs(2 * D, vec![sub("/w/x", 2 * D, true)], vec![]),
        &gone,
    );
    assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
    // A complete scan of a subtree holding it, finished after it went Missing.
    let out = observe(
        &mut reg,
        obs(3 * D, vec![sub("/", 3 * D, true)], vec![]),
        &gone,
    );
    assert_eq!(state(&reg, key), State::Deleted);
    assert_eq!(out.changes.last().unwrap().kind, EventKind::Deleted);
    assert_eq!(reg.get(key).unwrap().missing_since, Some(D));
}

#[test]
fn thirty_days_missing_with_the_volume_mounted_gives_deleted() {
    let (mut reg, key) = setup(&base().project(P));
    let gone = base().plain("/w");
    observe(&mut reg, refresh(D), &gone);
    observe(&mut reg, refresh(30 * D), &gone);
    assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
    observe(&mut reg, refresh(40 * D), &gone.volumes_unknown());
    assert_eq!(
        state(&reg, key),
        State::Missing(MissingWhy::Gone),
        "volume not confirmed"
    );
    observe(&mut reg, refresh(41 * D), &base().plain("/w"));
    assert_eq!(state(&reg, key), State::Deleted);
}

#[test]
fn deleted_is_pruned_after_retention_unless_pinned() {
    let gone = base().plain("/w");
    for pinned in [false, true] {
        let (mut reg, key) = setup(&base().project(P));
        crate::pin(&mut reg, key, pinned);
        observe(&mut reg, refresh(D), &gone);
        observe(&mut reg, refresh(31 * D), &gone);
        assert_eq!(state(&reg, key), State::Deleted);
        let out = observe(&mut reg, refresh(120 * D), &gone);
        assert!(out.pruned.is_empty());
        let out = observe(&mut reg, refresh(121 * D), &gone);
        assert_eq!(reg.get(key).is_none(), !pinned);
        assert_eq!(out.pruned, if pinned { vec![] } else { vec![key] });
    }
}

#[test]
fn deleted_is_not_examined_but_comes_back_when_found() {
    let (mut reg, key) = setup(&base().project(P));
    let gone = base().plain("/w");
    observe(&mut reg, refresh(D), &gone);
    observe(&mut reg, refresh(31 * D), &gone);
    observe(&mut reg, refresh(32 * D), &base().project(P));
    assert_eq!(state(&reg, key), State::Deleted);
    let f = found(P, remote("h:o/p"), &vol("/", 1));
    observe(&mut reg, obs(33 * D, vec![], vec![f]), &base().project(P));
    assert_eq!(state(&reg, key), State::Present);
    assert_eq!(reg.get(key).unwrap().missing_since, None);
}

#[test]
fn caps_on_events_past_paths_and_coverage() {
    let (mut reg, key) = setup(&base().project(P));
    for day in 1..40 {
        let fake = if day % 2 == 0 {
            base().project(P)
        } else {
            base().plain("/w")
        };
        observe(&mut reg, refresh(day * D), &fake);
    }
    assert_eq!(reg.get(key).unwrap().events.len(), crate::MAX_EVENTS);
    for i in 0..100 {
        observe(
            &mut reg,
            obs(i, vec![sub(&format!("/r{i}"), i, true)], vec![]),
            &base(),
        );
    }
    observe(
        &mut reg,
        obs(200, vec![sub("/r99", 200, false)], vec![]),
        &base(),
    );
    assert_eq!(reg.coverage.len(), crate::MAX_COVERAGE);
    assert_eq!(reg.coverage[0].root, PathBuf::from("/r99"));
    assert!(!reg.coverage[0].complete);
}
