# Map Permanent Deletion Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add working Clean generated, Recycle Bin, and confirmed Standard/Fast permanent deletion actions to real file/folder context menus in Disks → Space map.

**Architecture:** Reuse the existing `DiskActions` confirmation and inventory-update path. Put filesystem deletion and exact Windows locker discovery in `sweeploom-exec`; keep process control and channel polling in focused GUI modules. Aggregate treemap tiles never become deletion targets.

**Tech Stack:** Rust 1.95, egui 0.33, crossbeam-channel, sysinfo through `sweeploom-process`, windows-sys 0.61 Restart Manager.

## Global Constraints

- Canonicalize and identify every root before confirmation and again before deletion; refuse protected paths and root links.
- Never follow directory symlinks/junctions; never terminate SweepLoom, a critical process, or an unidentified process.
- Try deletion first. Query Restart Manager only for paths that actually failed with a sharing/lock error.
- Standard is the default. Fast uses at most four filesystem workers and deletes children before parents.
- Run work off the UI thread; support cancellation and truthful partial results.
- Do not touch user files in tests. Do not publish before owner inspection. Commit without co-authorship.

---

### Task 1: Shared permanent-deletion engine

**Files:**
- Create: `crates/sweeploom-exec/src/manual_delete.rs`
- Create: `crates/sweeploom-exec/src/manual_delete_tests.rs`
- Modify: `crates/sweeploom-exec/src/manual_trash.rs`
- Modify: `crates/sweeploom-exec/src/lib.rs`

**Interfaces:**
- Produces: `DeleteTarget`, `DeleteMode::{Standard, Fast}`, `DeleteProgress`, `DeleteFailure`, `DeleteResult`.
- Produces: `prepare_delete(path: &Path, home: &Path) -> Result<DeleteTarget, String>`.
- Produces: `delete_permanent(targets: &[DeleteTarget], home: &Path, mode: DeleteMode, cancel: &AtomicBool, progress: impl FnMut(DeleteProgress)) -> DeleteResult`.
- Produces: `retry_permanent(targets: &[DeleteTarget], home: &Path, mode: DeleteMode, cancel: &AtomicBool, progress: impl FnMut(DeleteProgress)) -> DeleteResult`; it rechecks identity but permits directory mtime changes caused by the first partial attempt.

- [ ] **Step 1: Write failing tests**

```rust
struct Fixture { home: PathBuf, root: PathBuf }
impl Fixture {
    fn new(mode: DeleteMode) -> Self {
        let home = std::env::temp_dir().join(format!(
            "sweeploom-delete-{}-{mode:?}", std::process::id()
        ));
        let root = home.join("old.bin");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(&root, b"old").unwrap();
        Self { home, root }
    }
}

#[test]
fn standard_and_fast_delete_nested_fixture_trees() {
    for mode in [DeleteMode::Standard, DeleteMode::Fast] {
        let fixture = Fixture::new(mode);
        let target = prepare_delete(&fixture.root, &fixture.home).unwrap();
        let result = delete_permanent(&[target], &fixture.home, mode,
            &AtomicBool::new(false), |_| {});
        assert_eq!(result.removed, [fixture.root.clone()]);
        assert!(!fixture.root.exists());
        assert!(result.failures.is_empty());
    }
}

#[test]
fn replaced_root_never_reaches_deletion() {
    let fixture = Fixture::new(DeleteMode::Standard);
    let target = prepare_delete(&fixture.root, &fixture.home).unwrap();
    std::fs::remove_file(&fixture.root).unwrap();
    std::fs::write(&fixture.root, b"replacement").unwrap();
    let result = delete_permanent(&[target], &fixture.home, DeleteMode::Standard,
        &AtomicBool::new(false), |_| {});
    assert!(result.removed.is_empty());
    assert_eq!(std::fs::read(&fixture.root).unwrap(), b"replacement");
}
```

Also cover cancellation, protected roots, nested symlinks, outermost-root deduplication, progress, and Fast’s four-worker bound.

- [ ] **Step 2: Run tests and verify failure**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-exec manual_delete`
Expected: FAIL because `manual_delete` and its API do not exist.

- [ ] **Step 3: Implement the minimal engine**

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeleteMode { #[default] Standard, Fast }

pub struct DeleteProgress {
    pub deleted: u64,
    pub current: Option<PathBuf>,
}

pub struct DeleteFailure {
    pub path: PathBuf,
    pub message: String,
    pub locked: bool,
}

#[derive(Default)]
pub struct DeleteResult {
    pub removed: Vec<PathBuf>,
    pub failures: Vec<DeleteFailure>,
    pub deleted_entries: u64,
    pub cancelled: bool,
}
```

Generalize `TrashTarget` into a manual target with public type aliases so existing Trash callers stay source-compatible. Standard deletion is a post-order `symlink_metadata` walk. Fast enumerates without following links, groups entries by descending depth, and processes each depth through a scoped four-worker queue before removing the parent depth. Classify Windows errors 32/33 as locked; do not call any locker API here.

- [ ] **Step 4: Run focused tests**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-exec`
Expected: all `sweeploom-exec` tests PASS.

### Task 2: Exact Windows locker discovery

**Files:**
- Create: `crates/sweeploom-exec/src/lockers.rs`
- Create: `crates/sweeploom-exec/src/lockers_windows.rs`
- Modify: `crates/sweeploom-exec/Cargo.toml`
- Modify: `crates/sweeploom-exec/src/lib.rs`

**Interfaces:**
- Produces: `ProcessLock { key: ProcessKey, name: String }` and `locking_processes(paths: &[PathBuf]) -> Result<Vec<ProcessLock>, String>`.

- [ ] **Step 1: Write failing pure conversion tests**

```rust
#[test]
fn self_critical_and_unknown_processes_are_refused() {
    assert!(acceptable(4, 0, RmCritical, 1).is_none());
    assert!(acceptable(std::process::id(), 10, RmConsole, 1).is_none());
    assert!(acceptable(42, 0, RmConsole, 1).is_none());
}
```

- [ ] **Step 2: Run and verify failure**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-exec lockers`
Expected: FAIL because locker discovery is absent.

- [ ] **Step 3: Implement the narrow FFI adapter**

Add only `Win32_Foundation`, `Win32_System_RestartManager`, and `Win32_System_Threading`. Allow unsafe code only in this crate’s narrow FFI surface, matching `sweeploom-autofill`. Start/end an RAII Restart Manager session, register only failed paths, handle `ERROR_MORE_DATA`, convert `FILETIME` to Unix milliseconds, deduplicate PID/start-time pairs, and reject self, `RmCritical`, and zero start times. Non-Windows returns `Unsupported`.

- [ ] **Step 4: Run tests**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-exec`
Expected: PASS, including the real Windows compile of Restart Manager calls.

### Task 3: Real Map menu and confirmation

**Files:**
- Modify: `apps/sweeploom-gui/src/disks/space_list.rs`
- Modify: `apps/sweeploom-gui/src/disks/space_body.rs`
- Modify: `apps/sweeploom-gui/src/disks/view_acts.rs`
- Create: `apps/sweeploom-gui/src/disk_delete.rs`
- Create: `apps/sweeploom-gui/src/disk_delete_ui.rs`
- Modify: `apps/sweeploom-gui/src/disk_actions.rs`
- Modify: `apps/sweeploom-gui/src/disk_pending.rs`
- Modify: `apps/sweeploom-gui/src/disk_dialog.rs`

**Interfaces:**
- Adds `Act::{Clean(PathBuf), Trash(PathBuf), Delete(PathBuf)}` routed to existing/new app methods.
- Adds `Pending::Delete` and `Pending::Unlock`; `DeleteMode` is stored in pending state, not in global preferences.

- [ ] **Step 1: Write failing target and dialog tests**

```rust
#[test]
fn only_real_file_and_directory_tiles_are_deletion_targets() {
    assert!(deletable(TileKind::File));
    assert!(deletable(TileKind::Dir));
    assert!(!deletable(TileKind::Files));
    assert!(!deletable(TileKind::More(3)));
}

fn pending_delete() -> Pending {
    let home = std::env::temp_dir().join(format!("sweeploom-dialog-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("old.bin");
    std::fs::write(&path, b"old").unwrap();
    let target = prepare_delete(&path, &home).unwrap();
    Pending::Delete {
        targets: vec![target],
        sizes: Sizes::known([3]),
        mode: DeleteMode::Standard,
    }
}

#[test]
fn permanent_confirmation_defaults_to_standard_and_names_irreversibility() {
    let (dialog, _) = pending_delete().dialog();
    assert_eq!(dialog.delete_mode, Some(DeleteMode::Standard));
    assert!(dialog.explainer.contains("cannot be undone"));
    assert!(dialog.confirm.contains("Permanently delete"));
}
```

- [ ] **Step 2: Run and verify failure**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-gui space_list`
Expected: FAIL because target classification and permanent confirmation are absent.

- [ ] **Step 3: Wire menu actions and dialogs**

Keep Reveal, Copy path, and Open in Cleanup. Add Clean generated where applicable, platform Trash, and a separated danger action `Permanently delete…`. Disable destructive actions while another cleanup/deletion is active. Pass `deletable` from `TileKind`; `(files)` and `More` retain navigation-only actions. The dialog lists full paths and measured sizes, warns `This cannot be undone`, and offers Standard/Fast radio buttons for directories.

- [ ] **Step 4: Run focused tests**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-gui disk_pending`
Expected: PASS.

### Task 4: Background execution, escalation, cancellation, and Map refresh

**Files:**
- Modify: `apps/sweeploom-gui/src/disk_actions.rs`
- Modify: `apps/sweeploom-gui/src/disk_delete.rs`
- Modify: `apps/sweeploom-gui/src/disk_delete_ui.rs`
- Modify: `apps/sweeploom-gui/src/app.rs`

**Interfaces:**
- `DiskActions` owns a deletion receiver, cancellation flag, and last progress.
- Completion calls one shared `apply_removed_paths` helper for Trash and permanent deletion.

- [ ] **Step 1: Write failing state-update tests**

```rust
#[test]
fn removed_zoom_target_resets_and_invalidates_map_cache() {
    let mut app = crate::app::for_tests();
    app.disks.ui.zoom = Some(PathBuf::from("/home/me/old/inner"));
    app.apply_removed_paths(&[PathBuf::from("/home/me/old")]);
    assert_eq!(app.disks.ui.zoom, None);
    assert!(app.disks.ui.tree.is_none());
}
```

Add result-summary tests for deleted/failed/cancelled counts and identity-safe process termination tests using a controlled child process only.

- [ ] **Step 2: Run and verify failure**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-gui disk_delete`
Expected: FAIL because the execution and refresh path is absent.

- [ ] **Step 3: Implement one deletion job**

Spawn deletion away from rendering, send bounded progress events, and poll them alongside Trash. If locked failures exist, discover exact lockers and open a second dialog listing names, PIDs, and affected roots. After explicit confirmation, stop using `ProcessControlBackend` with stable keys, wait at most five seconds, force only remaining matching processes, then retry. New errors remain errors. Cancellation stops new filesystem work and reports a partial result.

On success, remove paths from review/projects/AI/inventory, invalidate project sizes, clear removed zoom, invalidate the map tree/tiles, and request repaint. Do not claim success when failures remain.

- [ ] **Step 4: Run GUI tests**

Run: `cargo +stable-x86_64-pc-windows-gnu test --locked -p sweeploom-gui`
Expected: all GUI tests PASS.

### Task 5: Full verification and owner preview

**Files:**
- Modify only files listed above; preserve unrelated working-tree changes.

- [ ] **Step 1: Format and run architecture checks**

Run: `cargo +stable-x86_64-pc-windows-gnu fmt --all -- --check` and `powershell -File scripts/check-lines.ps1`.
Expected: no formatting differences; every tracked file ≤300 lines and Rust function ≤100 lines.

- [ ] **Step 2: Run the complete workspace suite**

Run: `cargo +stable-x86_64-pc-windows-gnu test --workspace --locked`.
Expected: all tests PASS; no unrelated OSV files are included in commits.

- [ ] **Step 3: Build and inspect the real release**

Run: `cargo +stable-x86_64-pc-windows-gnu build --release --locked -p sweeploom-gui`.
Expected: successful release. Inspect right-click menus for file, directory, `(files)`, and `N more`; test only temporary fixtures, including Standard/Fast, cancellation, and a controlled locked file. Verify short-window dialog scrolling and responsive frames.

- [ ] **Step 4: Commit without co-authorship**

```bash
git add crates/sweeploom-exec apps/sweeploom-gui/src/disk_actions.rs apps/sweeploom-gui/src/disk_pending.rs apps/sweeploom-gui/src/disk_dialog.rs apps/sweeploom-gui/src/disk_delete.rs apps/sweeploom-gui/src/disk_delete_ui.rs apps/sweeploom-gui/src/disks docs/superpowers/plans/2026-12-22-map-permanent-deletion.md
git commit -m "Add safe permanent deletion to Space map"
```

Do not push. Leave the release running for owner inspection.
