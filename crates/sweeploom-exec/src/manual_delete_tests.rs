use super::manual_delete::{DeleteMode, FAST_WORKERS, delete_permanent, prepare_delete};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

struct Fixture {
    home: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let home =
            std::env::temp_dir().join(format!("sweeploom-delete-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        Self { home }
    }

    fn nested(&self) -> PathBuf {
        let root = self.home.join("old");
        std::fs::create_dir_all(root.join("one/two")).unwrap();
        std::fs::create_dir_all(root.join("three")).unwrap();
        std::fs::write(root.join("root.bin"), b"root").unwrap();
        std::fs::write(root.join("one/two/leaf.bin"), b"leaf").unwrap();
        std::fs::write(root.join("three/other.bin"), b"other").unwrap();
        root
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn run(root: &Path, home: &Path, mode: DeleteMode) -> super::DeleteResult {
    let target = prepare_delete(root, home).unwrap();
    delete_permanent(&[target], home, mode, &AtomicBool::new(false), |_| {})
}

#[test]
fn standard_and_fast_delete_nested_fixture_trees() {
    for mode in [DeleteMode::Standard, DeleteMode::Fast] {
        let fixture = Fixture::new(&format!("nested-{mode:?}"));
        let root = fixture.nested();
        let canonical = std::fs::canonicalize(&root).unwrap();
        let result = run(&root, &fixture.home, mode);
        assert_eq!(result.removed, [canonical], "{mode:?}: {result:?}");
        assert!(!root.exists());
        assert!(result.failures.is_empty());
        assert_eq!(result.deleted_entries, 7);
    }
}

#[test]
fn replaced_root_never_reaches_deletion() {
    let fixture = Fixture::new("replacement");
    let root = fixture.home.join("old.bin");
    std::fs::write(&root, b"old").unwrap();
    let target = prepare_delete(&root, &fixture.home).unwrap();
    std::fs::remove_file(&root).unwrap();
    std::fs::write(&root, b"replacement").unwrap();
    let result = delete_permanent(
        &[target],
        &fixture.home,
        DeleteMode::Standard,
        &AtomicBool::new(false),
        |_| {},
    );
    assert!(result.removed.is_empty());
    assert_eq!(std::fs::read(&root).unwrap(), b"replacement");
    assert_eq!(result.failures.len(), 1);
}

#[test]
fn nested_targets_collapse_to_the_outermost_root() {
    let fixture = Fixture::new("outermost");
    let root = fixture.nested();
    let canonical = std::fs::canonicalize(&root).unwrap();
    let outer = prepare_delete(&root, &fixture.home).unwrap();
    let inner = prepare_delete(&root.join("one"), &fixture.home).unwrap();
    let result = delete_permanent(
        &[inner, outer],
        &fixture.home,
        DeleteMode::Fast,
        &AtomicBool::new(false),
        |_| {},
    );
    assert_eq!(result.removed, [canonical]);
    assert!(!root.exists());
}

#[test]
fn cancellation_before_work_is_a_truthful_partial_result() {
    let fixture = Fixture::new("cancelled");
    let root = fixture.nested();
    let target = prepare_delete(&root, &fixture.home).unwrap();
    let cancel = AtomicBool::new(true);
    let result = delete_permanent(&[target], &fixture.home, DeleteMode::Fast, &cancel, |_| {});
    assert!(result.cancelled);
    assert!(result.removed.is_empty());
    assert!(root.exists());
}

#[test]
fn cancellation_after_the_last_child_preserves_the_parent() {
    let fixture = Fixture::new("cancel-parent");
    let root = fixture.home.join("old");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("only.bin"), b"only").unwrap();
    let target = prepare_delete(&root, &fixture.home).unwrap();
    let cancel = AtomicBool::new(false);
    let result = delete_permanent(
        &[target],
        &fixture.home,
        DeleteMode::Standard,
        &cancel,
        |_| cancel.store(true, Ordering::Relaxed),
    );
    assert!(result.cancelled);
    assert!(root.exists(), "the parent must survive cancellation");
    assert!(result.removed.is_empty());
}

#[test]
fn protected_and_missing_roots_are_refused() {
    let fixture = Fixture::new("protected");
    assert!(prepare_delete(&fixture.home, &fixture.home).is_err());
    assert!(prepare_delete(&fixture.home.join(".ssh"), &fixture.home).is_err());
    assert!(prepare_delete(&fixture.home.join("missing"), &fixture.home).is_err());
}

#[test]
fn progress_reports_every_removed_entry() {
    let fixture = Fixture::new("progress");
    let root = fixture.nested();
    let target = prepare_delete(&root, &fixture.home).unwrap();
    let mut progress = Vec::new();
    let result = delete_permanent(
        &[target],
        &fixture.home,
        DeleteMode::Standard,
        &AtomicBool::new(false),
        |update| progress.push(update),
    );
    assert!(result.removed.len() == 1);
    assert_eq!(progress.last().map(|item| item.deleted), Some(7));
    assert!(progress.iter().all(|item| item.current.is_some()));
}

#[cfg(unix)]
#[test]
fn a_nested_symlink_is_removed_without_touching_its_target() {
    let fixture = Fixture::new("symlink");
    let root = fixture.nested();
    let outside = fixture.home.join("outside.bin");
    std::fs::write(&outside, b"keep").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    let result = run(&root, &fixture.home, DeleteMode::Fast);
    assert!(result.failures.is_empty());
    assert_eq!(std::fs::read(outside).unwrap(), b"keep");
}

#[test]
fn fast_mode_is_bounded_to_four_workers() {
    assert_eq!(FAST_WORKERS, 4);
}

#[cfg(windows)]
#[test]
fn only_real_sharing_errors_are_classified_as_locks() {
    assert!(super::manual_delete::is_lock_error(
        &std::io::Error::from_raw_os_error(32)
    ));
    assert!(super::manual_delete::is_lock_error(
        &std::io::Error::from_raw_os_error(33)
    ));
    assert!(!super::manual_delete::is_lock_error(
        &std::io::Error::from_raw_os_error(5)
    ));
}
