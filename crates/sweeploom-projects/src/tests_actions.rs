//! User actions: pin, forget, ignore, manual re-link.

use std::path::{Path, PathBuf};

use crate::test_support::*;
use crate::{EventKind, Found, Registry, RelinkError, State, forget, observe, pin, relink};

fn two() -> (Registry, u64, u64) {
    let fake = Fake::new().mount("/", 1).project("/w/a").project("/w/b");
    let mut reg = Registry::default();
    let a = register(
        &mut reg,
        found("/w/a", remote("h:o/a"), &vol("/", 1)),
        0,
        &fake,
    );
    let b = register(
        &mut reg,
        found("/w/b", remote("h:o/b"), &vol("/", 1)),
        D,
        &fake,
    );
    (reg, a, b)
}

#[test]
fn pin_and_forget() {
    let (mut reg, a, b) = two();
    assert!(pin(&mut reg, a, true));
    assert!(reg.get(a).unwrap().pinned);
    assert!(!pin(&mut reg, 999, true));
    reg.projects[1].parent = Some(a);
    reg.projects[1].suggest = vec![a];
    assert_eq!(forget(&mut reg, a).unwrap().key, a);
    let b = reg.get(b).unwrap();
    assert_eq!((b.parent, b.suggest.len()), (None, 0));
    assert!(forget(&mut reg, a).is_none());
}

#[test]
fn ignored_paths_are_capped_and_deduped() {
    let mut reg = Registry::default();
    for i in 0..(crate::MAX_IGNORED + 5) {
        reg.ignored.push(PathBuf::from(format!("/i/{i}")));
    }
    let fake = Fake::new().mount("/", 1).project("/i/0");
    let key = register(
        &mut reg,
        found("/w/x", remote("h:o/x"), &vol("/", 1)),
        0,
        &fake,
    );
    assert!(crate::forget_and_ignore(&mut reg, key));
    assert_eq!(reg.ignored.len(), crate::MAX_IGNORED);
    assert_eq!(reg.ignored.last().unwrap(), Path::new("/w/x"));
    assert!(crate::is_ignored(&reg, Path::new("/w/x/sub")));
    assert!(!crate::forget_and_ignore(&mut reg, key));
}

#[test]
fn relink_refuses_bad_pairs() {
    let (mut reg, a, b) = two();
    assert_eq!(relink(&mut reg, a, a, D), Err(RelinkError::SameProject));
    assert_eq!(relink(&mut reg, a, 999, D), Err(RelinkError::NoSuchProject));
    assert_eq!(relink(&mut reg, a, b, D), Err(RelinkError::NotMissing));
    observe(
        &mut reg,
        refresh(2 * D),
        &Fake::new().mount("/", 1).project("/w/a"),
    );
    assert_eq!(state(&reg, b), State::Missing(crate::MissingWhy::Gone));
    observe(&mut reg, refresh(3 * D), &Fake::new().mount("/", 1));
    assert_eq!(
        relink(&mut reg, b, a, 3 * D),
        Err(RelinkError::TargetNotPresent)
    );
    assert!(!RelinkError::NotMissing.to_string().is_empty());
}

#[test]
fn relink_keeps_the_missing_key_and_history() {
    let (mut reg, a, b) = two();
    let child = register(
        &mut reg,
        Found {
            path: PathBuf::from("/w/b/sub"),
            parent: Some(PathBuf::from("/w/b")),
            ..Found::default()
        },
        D,
        &Fake::new().mount("/", 1),
    );
    assert_eq!(reg.get(child).unwrap().parent, Some(b));
    // a goes Missing; the user says b is a.
    observe(
        &mut reg,
        refresh(2 * D),
        &Fake::new()
            .mount("/", 1)
            .project("/w/b")
            .project("/w/b/sub"),
    );
    assert_eq!(state(&reg, a), State::Missing(crate::MissingWhy::Gone));
    relink(&mut reg, a, b, 3 * D).unwrap();
    assert!(reg.get(b).is_none());
    let p = reg.get(a).unwrap();
    assert_eq!(
        (p.path.as_path(), p.state),
        (Path::new("/w/b"), State::Present)
    );
    assert_eq!(p.first_seen, 0);
    assert_eq!(p.past_paths[0].path, Path::new("/w/a"));
    assert_eq!(p.identity.remote.as_deref(), Some("h/o/b"));
    assert!(matches!(
        p.events.last().unwrap().kind,
        EventKind::Relinked { .. }
    ));
    assert_eq!(p.moved_from(3 * D, 30), Some(Path::new("/w/a")));
    assert_eq!(reg.get(child).unwrap().parent, Some(a));
}
