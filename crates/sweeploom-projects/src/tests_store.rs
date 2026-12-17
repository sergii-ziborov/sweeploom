//! `projects.json`: round trip, corrupt and other-version files, the local directory.

use std::path::{Path, PathBuf};

use crate::test_support::*;
use crate::{FILE, LoadNote, Registry, load, local_dir_from, save};

fn sample() -> Registry {
    let fake = Fake::new().mount("/", 1).project("/w/a");
    let mut reg = Registry::default();
    register(
        &mut reg,
        found("/w/a", remote("https://u:tok@h/o/a.git"), &vol("/", 1)),
        3,
        &fake,
    );
    crate::observe(&mut reg, obs(4, vec![sub("/w", 4, true)], vec![]), &fake);
    reg
}

#[test]
fn a_registry_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let reg = sample();
    save(dir.path(), &reg).unwrap();
    let loaded = load(dir.path());
    assert_eq!(loaded.note, None);
    assert_eq!(loaded.registry, reg);
    assert!(!dir.path().join(format!("{FILE}.tmp")).exists());
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(!text.contains("tok"), "no credential is stored");
}

#[test]
fn a_missing_file_is_an_empty_registry() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = load(&dir.path().join("nowhere"));
    assert_eq!((loaded.registry, loaded.note), (Registry::default(), None));
}

#[test]
fn corrupt_or_other_version_files_are_set_aside() {
    for body in [
        "{not json",
        r#"{"version":99,"projects":[]}"#,
        r#"{"projects":[]}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), body).unwrap();
        std::fs::write(dir.path().join(format!("{FILE}.bad")), "older").unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.note, Some(LoadNote::Bad), "{body}");
        assert_eq!(loaded.registry, Registry::default());
        assert!(!dir.path().join(FILE).exists());
        let bad = std::fs::read_to_string(dir.path().join(format!("{FILE}.bad"))).unwrap();
        assert_eq!(bad, body);
    }
}

#[test]
fn unknown_fields_and_variants_from_a_newer_version_still_load() {
    let body = r#"{"version":1,"future":true,"next_key":5,"projects":[{"key":4,"path":"/w/a",
        "state":"Present","kinds":["Cargo","Haskell"],"events":[{"at":1,"type":"Starred"}],
        "health":{"x":1}}]}"#;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), body).unwrap();
    let loaded = load(dir.path());
    assert_eq!(loaded.note, None);
    let p = &loaded.registry.projects[0];
    assert_eq!(p.kinds, vec![crate::Kind::Cargo, crate::Kind::Other]);
    assert_eq!(p.events[0].kind, crate::EventKind::Other);
    let mut reg = loaded.registry;
    assert_eq!(reg.alloc_key(), 5);
}

#[test]
fn keys_are_never_reused() {
    let mut reg = Registry {
        next_key: 1,
        ..sample()
    };
    let used = reg.projects[0].key;
    assert!(reg.alloc_key() > used);
}

#[test]
fn the_registry_lives_in_the_local_directory() {
    let app = Path::new("/roaming/sweeploom");
    assert_eq!(
        local_dir_from(app, Some(Path::new("/local"))),
        PathBuf::from("/local/sweeploom")
    );
    assert_eq!(local_dir_from(app, None), app);
    assert_eq!(local_dir_from(app, Some(Path::new(""))), app);
    if !cfg!(windows) {
        assert_eq!(crate::local_dir(app), app);
    }
}
