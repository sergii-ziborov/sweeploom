use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::*;

fn p(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn meta(bytes: u64, mtime: u64) -> FileMeta {
    FileMeta {
        bytes,
        allocated: None,
        mtime: Some(UNIX_EPOCH + Duration::from_secs(mtime)),
    }
}

fn names(subtrees: &[WalkedSubtree], complete: bool) -> Vec<PathBuf> {
    subtrees
        .iter()
        .filter(|item| item.complete == complete)
        .map(|item| item.root.clone())
        .collect()
}

#[test]
fn notes_keep_markers_and_lockfile_signatures_only() {
    let mut notes = DirNotes::default();
    notes.file(Path::new("/r/app/Cargo.toml"), &meta(10, 5));
    notes.file(Path::new("/r/app/Cargo.lock"), &meta(1234, 99));
    notes.file(Path::new("/r/app/requirements-dev.txt"), &meta(7, 0));
    notes.file(Path::new("/r/app/id_rsa"), &meta(1, 1));
    notes.file(Path::new("/r/app/server.pem"), &meta(1, 1));
    notes.file(Path::new("/r/app/README.md"), &meta(1, 1));
    notes.dir(Path::new("/r/app/.git"));
    notes.dir(Path::new("/r/app/App.xcodeproj"));
    notes.dir(Path::new("/r/app/src"));
    let facts = notes.into_facts(Path::new("/r/app"));
    assert_eq!(facts.path, p("/r/app"));
    assert_eq!(
        facts.markers,
        [".git", "App.xcodeproj", "Cargo.toml"].map(String::from)
    );
    let locks: Vec<(&str, u64, u64)> = facts
        .locks
        .iter()
        .map(|lock| (lock.name.as_str(), lock.size, lock.mtime))
        .collect();
    assert_eq!(
        locks,
        [("Cargo.lock", 1234, 99), ("requirements-dev.txt", 7, 0)]
    );
}

#[test]
fn notes_are_bounded_and_a_folder_without_a_marker_has_none() {
    let mut notes = DirNotes::default();
    for index in 0..40 {
        notes.file(Path::new(&format!("/r/x/App{index}.csproj")), &meta(1, 1));
        notes.file(
            Path::new(&format!("/r/x/requirements{index}.txt")),
            &meta(1, 1),
        );
    }
    let facts = notes.into_facts(Path::new("/r/x"));
    assert_eq!(facts.markers.len(), MAX_NAMES);
    assert_eq!(facts.locks.len(), MAX_NAMES);
    let mut lonely = DirNotes::default();
    lonely.file(Path::new("/r/y/Cargo.lock"), &meta(1, 1));
    let mut fold = Fold::default();
    fold.project_dir(Path::new("/r/y"), lonely, Path::new("/r"), 10);
    assert!(fold.projects.is_empty() && fold.facts.is_empty() && !fold.truncated);
}

#[test]
fn project_dir_skips_noise_and_flags_truncation() {
    let root = Path::new("/r");
    let marker = |dir: &str| {
        let mut notes = DirNotes::default();
        notes.file(&Path::new(dir).join("package.json"), &meta(1, 1));
        notes
    };
    let mut fold = Fold::default();
    for dir in [
        "/r/app",
        "/r/node_modules/dep",
        "/r/.hidden/x",
        "/r/app/target/debug/y",
        "/r/other",
        "/r/third",
    ] {
        fold.project_dir(Path::new(dir), marker(dir), root, 2);
    }
    assert_eq!(fold.projects, [p("/r/app"), p("/r/other")]);
    assert_eq!(fold.facts.len(), 2);
    assert!(fold.truncated);
    // Listing the same folder twice never doubles it.
    fold.project_dir(Path::new("/r/app"), marker("/r/app"), root, 5);
    assert_eq!(fold.facts.len(), 2);
}

#[test]
fn a_clean_walk_covers_the_root_alone() {
    let root = p("/r");
    let mut cover = Cover::default();
    cover.opened(root.clone(), 2, false);
    assert_eq!(cover.closed(&p("/r/a"), &root, false), None);
    assert_eq!(cover.closed(&p("/r/b"), &root, false), Some(root.clone()));
    assert_eq!(cover.closed(&root, &root, false), None);
    let walked = subtrees(&root, cover.into_frontier());
    assert_eq!(
        walked,
        [WalkedSubtree {
            root,
            complete: true
        }]
    );
}

#[test]
fn an_error_makes_only_its_own_chain_incomplete() {
    let root = p("/r");
    let mut cover = Cover::default();
    cover.opened(root.clone(), 3, false);
    cover.opened(p("/r/a"), 2, false);
    assert_eq!(cover.closed(&p("/r/a/a1"), &root, false), None);
    // a2 could not be read: a, and so the root, are incomplete.
    assert_eq!(cover.closed(&p("/r/a/a2"), &root, true), Some(p("/r/a")));
    assert_eq!(cover.closed(&p("/r/a"), &root, false), None);
    assert_eq!(cover.closed(&p("/r/b"), &root, false), None);
    assert_eq!(cover.closed(&p("/r/c"), &root, false), Some(root.clone()));
    assert_eq!(cover.closed(&root, &root, false), None);
    let walked = subtrees(&root, cover.into_frontier());
    assert_eq!(names(&walked, false), [root]);
    assert_eq!(names(&walked, true), [p("/r/a/a1"), p("/r/b"), p("/r/c")]);
}

#[test]
fn an_unreadable_root_is_incomplete_and_covers_nothing() {
    let root = p("/r");
    let mut cover = Cover::default();
    assert_eq!(cover.closed(&root, &root, true), None);
    let walked = subtrees(&root, cover.into_frontier());
    assert_eq!(
        walked,
        [WalkedSubtree {
            root,
            complete: false
        }]
    );
}

#[test]
fn clean_subtrees_where_no_project_is_recorded_are_not_reported() {
    let root = p("/r");
    let frontier = vec![p("/r/b"), p("/r/node_modules"), p("/r/.cache"), p("/r/a")];
    let walked = subtrees(&root, frontier);
    assert_eq!(names(&walked, true), [p("/r/a"), p("/r/b")]);
    assert_eq!(names(&walked, false), [root]);
}

#[test]
fn the_bookkeeping_is_bounded() {
    let root = p("/r");
    let mut cover = Cover::default();
    let many = MAX_CLEAN_KIDS + 10;
    cover.opened(root.clone(), many + 1, false);
    for index in 0..many {
        let kid = root.join(format!("k{index}"));
        cover.closed(&kid, &root, false);
    }
    cover.closed(&root.join("bad"), &root, true);
    cover.closed(&root, &root, false);
    let frontier = cover.into_frontier();
    assert_eq!(frontier.len(), MAX_CLEAN_KIDS);
    let walked = subtrees(
        &root,
        (0..5000).map(|n| root.join(format!("d{n:04}"))).collect(),
    );
    assert_eq!(walked.len(), MAX_REPORTED + 1);
    assert_eq!(walked[1].root, root.join("d0000"));
}
