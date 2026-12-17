//! Seeds, ignored paths and member folders.

use std::path::PathBuf;

use crate::test_support::*;
use crate::{Found, MissingWhy, Registry, State, observe};

const P: &str = "/w/p";

fn base() -> Fake {
    Fake::new().mount("/", 1)
}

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

#[test]
fn a_seed_registers_unknown_paths_but_never_changes_known_ones() {
    let (mut reg, key) = setup(&base().project(P));
    observe(&mut reg, refresh(D), &base());
    let seed = |path: &str| Found {
        path: PathBuf::from(path),
        seed: true,
        ..Found::default()
    };
    let out = observe(
        &mut reg,
        obs(2 * D, vec![], vec![seed(P), seed("/w/new")]),
        &base(),
    );
    assert_eq!(state(&reg, key), State::Missing(MissingWhy::Gone));
    assert_eq!(reg.get(key).unwrap().kinds.len(), 2, "facts kept");
    assert_eq!(out.changes.len(), 1);
    assert_eq!(
        reg.by_path(std::path::Path::new("/w/new")).unwrap().state,
        State::Present
    );
}

#[test]
fn ignored_paths_are_never_registered() {
    let (mut reg, key) = setup(&base().project(P));
    assert!(crate::forget_and_ignore(&mut reg, key));
    let f = found("/w/p/sub", remote("h:o/s"), &vol("/", 1));
    observe(
        &mut reg,
        obs(D, vec![], vec![found(P, remote("h:o/p"), &vol("/", 1)), f]),
        &base(),
    );
    assert!(reg.projects.is_empty());
    assert!(crate::unignore(&mut reg, std::path::Path::new(P)));
    register(
        &mut reg,
        found(P, remote("h:o/p"), &vol("/", 1)),
        2 * D,
        &base(),
    );
    assert_eq!(reg.projects.len(), 1);
}

#[test]
fn a_member_folder_is_absorbed_and_never_registered_again() {
    let fake = base().project(P).project("/w/p/web");
    let mut reg = Registry::default();
    let seed = Found {
        path: PathBuf::from("/w/p/web"),
        seed: true,
        ..Found::default()
    };
    let web = register(&mut reg, seed.clone(), 0, &fake);
    let mut p = found(P, remote("h:o/p"), &vol("/", 1));
    p.members.push(crate::Member {
        rel: PathBuf::from("web"),
        kinds: vec![crate::Kind::Npm],
    });
    let out = observe(&mut reg, obs(D, vec![], vec![p]), &fake);
    assert_eq!(out.absorbed, vec![web]);
    assert_eq!(reg.projects.len(), 1);
    observe(&mut reg, obs(2 * D, vec![], vec![seed]), &fake);
    assert_eq!(reg.projects.len(), 1, "a member is not a separate project");
}
