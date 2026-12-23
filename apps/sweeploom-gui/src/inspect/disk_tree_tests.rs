use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sweeploom_procio::{OpenFile, OpenKind};

use super::disk_tree::{Item, Line, files_chip, flatten, group, totals};

fn base() -> PathBuf {
    std::env::temp_dir().join("sl-tree-test")
}

fn item(path: PathBuf, kind: OpenKind, read: bool, write: bool, owner: Option<&str>) -> Item {
    Item {
        file: OpenFile {
            path,
            kind,
            read,
            write,
        },
        owner: owner.map(str::to_owned),
        observation: (1, 1),
    }
}

fn file(dir: &str, name: &str, write: bool) -> Item {
    item(
        base().join(dir).join(name),
        OpenKind::File,
        true,
        write,
        None,
    )
}

#[test]
fn files_group_by_folder_with_write_access_first() {
    let items = [
        file("deps", "a.rlib", false),
        file("deps", "b.rlib", false),
        file("deps", "c.rlib", false),
        file("fingerprint", "x.json", true),
        file("fingerprint", "y.json", false),
    ];
    let folders = group(&items, Path::new("nowhere"), "");
    assert_eq!(folders.len(), 2);
    // The folder with a writer comes first although it has fewer files.
    assert!(folders[0].path.ends_with("fingerprint"));
    assert_eq!(folders[0].writers(), 1);
    assert!(folders[0].rows[0].write, "write rows sort first");
    assert_eq!(totals(&folders), (5, 2));
}

#[test]
fn counts_break_ties_between_folders_without_writers() {
    let items = [
        file("one", "a", false),
        file("two", "a", false),
        file("two", "b", false),
    ];
    let folders = group(&items, Path::new("nowhere"), "");
    assert!(folders[0].path.ends_with("two"));
}

#[test]
fn directories_have_no_rows_and_mark_the_folder_held() {
    let dir = base().join("proj");
    let items = [item(dir.clone(), OpenKind::Dir, false, false, None)];
    let folders = group(&items, Path::new("nowhere"), "");
    assert_eq!(folders.len(), 1);
    assert!(folders[0].held);
    assert!(folders[0].rows.is_empty());
    // A held folder has nothing to expand.
    let lines = flatten(&folders, &HashSet::from([dir]), true);
    assert!(matches!(lines.as_slice(), [Line::Folder(_, false)]));
}

#[test]
fn home_becomes_a_tilde() {
    let home = base().join("home");
    let items = [item(
        home.join("code").join("a.rs"),
        OpenKind::File,
        true,
        false,
        None,
    )];
    let folders = group(&items, &home, "");
    assert!(folders[0].label.starts_with('~'));
    assert!(folders[0].label.ends_with("code"));
}

#[test]
fn filter_matches_a_path_substring_and_keeps_owners() {
    let mut items = vec![
        file("deps", "keep.rlib", false),
        file("deps", "drop.json", true),
    ];
    items[0].owner = Some("node · 18244".to_owned());
    let folders = group(&items, Path::new("nowhere"), "KEEP");
    assert_eq!(totals(&folders), (1, 1));
    assert_eq!(folders[0].rows[0].owner.as_deref(), Some("node · 18244"));
    assert!(group(&items, Path::new("nowhere"), "zzz").is_empty());
    // A folder whose own path matches keeps every file.
    assert_eq!(totals(&group(&items, Path::new("nowhere"), "deps")), (2, 1));
}

#[test]
fn flatten_shows_files_only_for_open_folders() {
    let items = [file("deps", "a", false), file("other", "b", false)];
    let folders = group(&items, Path::new("nowhere"), "");
    let mut open = HashSet::new();
    assert_eq!(flatten(&folders, &open, false).len(), 2);
    open.insert(folders[0].path.clone());
    assert_eq!(flatten(&folders, &open, false).len(), 3);
    assert_eq!(flatten(&folders, &HashSet::new(), true).len(), 4);
}

#[test]
fn chips_read_in_singular_and_plural() {
    assert_eq!(files_chip(0), "");
    assert_eq!(files_chip(1), "1 file");
    assert_eq!(files_chip(12), "12 files");
}

#[cfg(windows)]
#[test]
fn unc_files_group_under_their_share_folder() {
    let items = [item(
        PathBuf::from(r"\\server\share\dir\a.txt"),
        OpenKind::File,
        true,
        false,
        None,
    )];
    let folders = group(&items, Path::new(r"C:\Users\me"), "");
    assert_eq!(folders[0].label, r"\\server\share\dir");
}
