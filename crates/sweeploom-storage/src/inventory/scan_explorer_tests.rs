//! Stop, unreadable folders, git roots and umbrella cache rows of the Explorer walk.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::scan_shared::record_unread;
use super::{DirectoryNode, InventoryLimits, scan_inventory, scan_inventory_cancellable};

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "sweeploom-explorer-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|item| item.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    crate::canonical_path(&root)
}

fn write(dir: &Path, name: &str, bytes: usize) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), vec![0_u8; bytes]).unwrap();
}

fn child<'a>(node: &'a DirectoryNode, name: &str) -> &'a DirectoryNode {
    node.children
        .iter()
        .find(|item| item.path.file_name().is_some_and(|file| file == name))
        .unwrap_or_else(|| panic!("{name} missing under {}", node.path.display()))
}

#[test]
fn a_stopped_scan_returns_fast_and_is_capped() {
    let root = temp_root("stop");
    for index in 0..20 {
        write(
            &root.join(format!("dir{index}")).join("sub"),
            "file.bin",
            64,
        );
    }
    let stop = AtomicBool::new(true);
    let started = std::time::Instant::now();
    let report = scan_inventory_cancellable(&root, InventoryLimits::gui(), &stop, |_| {}).unwrap();
    fs::remove_dir_all(&root).ok();
    assert!(report.capped, "a stopped walk is flagged capped");
    assert!(report.tree.incomplete);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn an_unset_stop_flag_scans_everything() {
    let root = temp_root("nostop");
    write(&root.join("a"), "file.bin", 100);
    let stop = AtomicBool::new(false);
    let report = scan_inventory_cancellable(&root, InventoryLimits::gui(), &stop, |_| {}).unwrap();
    fs::remove_dir_all(&root).ok();
    assert!(!report.capped);
    assert_eq!(report.tree.logical_bytes, 100);
    assert!(report.unread.is_empty());
}

#[test]
fn unread_keeps_outermost_folders_up_to_the_cap() {
    let mut list = Vec::new();
    record_unread(&mut list, Path::new("/a/b"));
    record_unread(&mut list, Path::new("/a/b/c"));
    record_unread(&mut list, Path::new("/a/bc"));
    assert_eq!(list, [PathBuf::from("/a/b"), PathBuf::from("/a/bc")]);
    for index in 0..300 {
        record_unread(&mut list, Path::new(&format!("/x/{index}")));
    }
    assert_eq!(list.len(), 200);
}

#[cfg(unix)]
#[test]
fn a_folder_without_read_permission_is_listed_as_unread() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp_root("unread");
    let locked = root.join("locked");
    write(&locked, "file.bin", 10);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let readable = fs::read_dir(&locked).is_ok();
    let report = scan_inventory(&root, InventoryLimits::gui()).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&root).ok();
    if !readable {
        assert_eq!(report.unread, [locked]);
    }
}

#[test]
fn git_roots_come_from_the_project_markers() {
    let root = temp_root("git");
    fs::create_dir_all(root.join("with-git").join(".git")).unwrap();
    write(&root.join("with-git"), "Cargo.toml", 4);
    write(&root.join("no-git"), "Cargo.toml", 4);
    let report = scan_inventory(&root, InventoryLimits::gui()).unwrap();
    fs::remove_dir_all(&root).ok();
    assert_eq!(report.git_roots, [root.join("with-git")]);
    assert_eq!(report.projects.len(), 2);
}

#[test]
fn umbrella_cache_folders_keep_their_tool_folders_as_rows() {
    let root = temp_root("cache");
    write(
        &root.join(".cache").join("huggingface").join("hub"),
        "m.bin",
        50,
    );
    write(&root.join(".cache").join("pip"), "w.bin", 20);
    write(
        &root.join("Library").join("Caches").join("com.app"),
        "c.bin",
        5,
    );
    write(
        &root.join("app").join("node_modules").join("dep"),
        "i.js",
        8,
    );
    write(&root.join("app"), "package.json", 2);
    let report = scan_inventory(&root, InventoryLimits::gui()).unwrap();
    fs::remove_dir_all(&root).ok();
    let cache = child(&report.tree, ".cache");
    assert_eq!(cache.children.len(), 2, "tool folders stay rows");
    assert!(child(cache, "huggingface").children.is_empty());
    let caches = child(child(&report.tree, "Library"), "Caches");
    assert_eq!(caches.children.len(), 1);
    let modules = child(child(&report.tree, "app"), "node_modules");
    assert!(modules.children.is_empty(), "node_modules stays flat");
}

#[test]
fn a_counting_scan_builds_no_preview_and_reports_the_same_tree() {
    let root = temp_root("counting");
    write(&root.join("a"), "one.bin", 100);
    write(&root.join("b").join("c"), "two.bin", 50);
    let stop = AtomicBool::new(false);
    let mut previews = 0;
    let counted = super::scan_inventory_counting(&root, InventoryLimits::gui(), &stop, |tick| {
        previews += usize::from(tick.root.is_some());
    })
    .unwrap();
    let full = scan_inventory(&root, InventoryLimits::gui()).unwrap();
    fs::remove_dir_all(&root).ok();
    assert_eq!(previews, 0, "no tick carries a preview tree");
    assert_eq!(counted.tree, full.tree);
    assert_eq!(counted.tree.logical_bytes, 150);
}

#[test]
fn queue_totals_match_the_preview_totals() {
    let root = temp_root("totals");
    write(&root.join("a"), "one.bin", 100);
    write(&root.join("b"), "two.bin", 50);
    let shared = super::scan_shared::Shared::new(InventoryLimits::gui());
    let queue = super::scan_queue::Queue::new(&root, &shared);
    queue.work();
    let preview = queue.preview();
    assert_eq!(
        queue.totals(),
        (preview.logical_bytes, preview.allocated_bytes)
    );
    fs::remove_dir_all(&root).ok();
}
