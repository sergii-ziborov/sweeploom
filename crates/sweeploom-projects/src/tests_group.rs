//! Grouping marker directories into projects, and enriching them.

use std::path::{Path, PathBuf};

use crate::test_support::*;
use crate::{Bounds, DirFacts, Grouped, Kind, LockRef, enrich, group};

fn dir(path: &str, kinds: &[Kind], git: bool) -> DirFacts {
    DirFacts {
        path: PathBuf::from(path),
        kinds: kinds.to_vec(),
        git,
        locks: Vec::new(),
    }
}

fn bounds(walk_root: &str) -> Bounds {
    Bounds {
        walk_root: PathBuf::from(walk_root),
        home: Some(PathBuf::from("/home/u")),
        volume_roots: vec![PathBuf::from("/"), PathBuf::from("/mnt/d")],
    }
}

fn by_path<'a>(groups: &'a [Grouped], path: &str) -> &'a Grouped {
    groups
        .iter()
        .find(|g| g.path == Path::new(path))
        .unwrap_or_else(|| panic!("{path} not a project"))
}

#[test]
fn a_git_root_owns_its_marker_dirs_and_nested_repos_are_separate() {
    let mut app = dir("/home/u/src/app", &[Kind::Cargo], true);
    app.locks.push(LockRef {
        rel: "Cargo.lock".into(),
        size: 1,
        mtime: 1,
    });
    let mut web = dir("/home/u/src/app/web", &[Kind::Npm], false);
    web.locks.push(LockRef {
        rel: "package-lock.json".into(),
        size: 2,
        mtime: 2,
    });
    let dirs = vec![
        dir("/home/u/src/app/crates/core", &[Kind::Cargo], false),
        web,
        app,
        dir("/home/u/src/app/vendor/lib", &[Kind::Cmake], true),
        dir("/home/u/src/app/vendor/lib/sub", &[Kind::Cmake], false),
        dir("/home/u/src/app/docs", &[], false),
    ];
    let groups = group(&bounds("/home/u"), &dirs);
    assert_eq!(groups.len(), 2);
    let app = by_path(&groups, "/home/u/src/app");
    assert!(app.git);
    assert_eq!(app.kinds, vec![Kind::Cargo, Kind::Npm, Kind::Git]);
    let rels: Vec<&Path> = app.members.iter().map(|m| m.rel.as_path()).collect();
    assert_eq!(rels, [Path::new("web"), Path::new("crates/core")]);
    let locks: Vec<&Path> = app.locks.iter().map(|l| l.rel.as_path()).collect();
    assert_eq!(
        locks,
        [Path::new("Cargo.lock"), Path::new("web/package-lock.json")]
    );
    let lib = by_path(&groups, "/home/u/src/app/vendor/lib");
    assert_eq!(lib.parent.as_deref(), Some(Path::new("/home/u/src/app")));
    assert_eq!(lib.members.len(), 1);
}

#[test]
fn without_git_the_outermost_marker_dir_is_the_root_up_to_depth_six() {
    let dirs = vec![
        dir("/w/mono", &[Kind::Npm], false),
        dir("/w/mono/a/b/c/d/e/f", &[Kind::Npm], false),
        dir("/w/mono/a/b/c/d/e/f/g", &[Kind::Npm], false),
    ];
    let groups = group(&bounds("/w"), &dirs);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].members.len(), 1);
    assert!(groups[0].members_truncated);
    assert_eq!(groups[0].parent, None);
}

#[test]
fn members_are_capped() {
    let mut dirs = vec![dir("/w/sdk", &[Kind::Dart], true)];
    for i in 0..(crate::MAX_MEMBERS + 50) {
        dirs.push(dir(
            &format!("/w/sdk/packages/p{i:03}"),
            &[Kind::Dart],
            false,
        ));
    }
    let groups = group(&bounds("/w"), &dirs);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].members.len(), crate::MAX_MEMBERS);
    assert!(groups[0].members_truncated);
}

#[test]
fn a_dotfiles_repo_in_home_never_swallows_home() {
    let dirs = vec![
        dir("/home/u", &[], true),
        dir("/home/u/src/a", &[Kind::Go], false),
        dir("/home/u/src/b", &[Kind::Go], true),
    ];
    let groups = group(&bounds("/home/u"), &dirs);
    assert_eq!(groups.len(), 3);
    assert!(by_path(&groups, "/home/u/src/a").parent.is_none());
    assert!(by_path(&groups, "/home/u/src/b").parent.is_none());
    assert!(by_path(&groups, "/home/u").members.is_empty());
}

#[test]
fn volume_and_file_system_roots_never_enclose() {
    let dirs = vec![
        dir("/mnt/d", &[Kind::Npm], false),
        dir("/mnt/d/x", &[Kind::Npm], false),
        dir("/", &[Kind::Npm], false),
        dir("/srv/y", &[Kind::Npm], false),
    ];
    let groups = group(&bounds("/"), &dirs);
    assert_eq!(groups.len(), 4);
}

#[test]
fn nothing_outside_the_walk_root_is_grouped() {
    let dirs = vec![
        dir("/w/a", &[Kind::Npm], true),
        dir("/elsewhere/b", &[Kind::Npm], true),
        dir("/w/a", &[Kind::Cargo], false),
    ];
    let groups = group(&bounds("/w"), &dirs);
    assert_eq!(groups.len(), 1, "duplicates merge, outside paths dropped");
    assert_eq!(groups[0].kinds, vec![Kind::Cargo, Kind::Npm, Kind::Git]);
    // The walk root itself may be a project (a scan of one repository).
    let groups = group(
        &bounds("/w/a"),
        &[dir("/w/a", &[], true), dir("/w/a/m", &[Kind::Npm], false)],
    );
    assert_eq!((groups.len(), groups[0].members.len()), (1, 1));
}

#[test]
fn enrich_reads_identity_of_git_roots_and_the_volume() {
    let fake = Fake::new()
        .mount("/", 1)
        .identity("/w/a", remote("git@h:o/a.git"));
    let groups = group(
        &bounds("/w"),
        &[
            dir("/w/a", &[Kind::Cargo], true),
            dir("/w/b", &[Kind::Npm], false),
        ],
    );
    let found = enrich(groups, &fake);
    let a = found.iter().find(|f| f.path == Path::new("/w/a")).unwrap();
    let b = found.iter().find(|f| f.path == Path::new("/w/b")).unwrap();
    assert_eq!(
        a.identity.as_ref().unwrap().remote.as_deref(),
        Some("h/o/a")
    );
    assert!(!b.identity.as_ref().unwrap().git);
    assert!(b.identity.as_ref().unwrap().manifest_fp.is_some());
    assert_eq!(a.volume, Some(vol("/", 1)));
    assert_eq!((a.name.as_deref(), a.seed), (Some("a"), false));
}
