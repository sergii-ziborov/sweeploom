# Cleanup Permanent Deletion Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bring Cleanup → Project output to the already approved shared-deletion design: permanent Standard/Fast deletion, exact row actions, mixed-selection handling, and a clear What can I do? assessment.

**Architecture:** Reuse `request_delete`, its confirmation, background worker, Restart Manager escalation, cancellation, and inventory updates from Space map. Add only Cleanup routing and a read-only assessment view; do not create a second deletion engine. Native Docker/Ollama/simulator objects stay on their native backends.

**Tech Stack:** Rust 1.95, egui 0.33, existing `sweeploom-exec` deletion and Trash APIs.

## Global Constraints

- Canonical path and identity checks, protected-path policy, and link/junction refusal remain in `sweeploom-exec`.
- Permanent deletion starts with Standard mode; Fast is an explicit confirmation choice.
- Never terminate SweepLoom, critical, or unidentified processes; query lockers only after actual lock failures.
- A generated-cleanup blocker does not automatically block a manual Trash/permanent action.
- One invalid selected root is reported and skipped without discarding other valid roots.
- Native Cleanup objects do not acquire raw filesystem permanent deletion merely because they expose a path.
- Keep files below 300 lines and Rust functions below 100 lines. Commit without co-authorship; do not publish before owner inspection.

---

### Task 1: Route Project output to the existing permanent-deletion engine

**Files:**
- Modify: `apps/sweeploom-gui/src/disk_actions.rs`
- Modify: `apps/sweeploom-gui/src/disk_toolbar.rs`
- Modify: `apps/sweeploom-gui/src/disk_delete.rs`
- Modify: `apps/sweeploom-gui/src/disk_pending.rs`
- Modify: `apps/sweeploom-gui/src/disk_delete_tests.rs`

**Interfaces:**
- Adds `PathAction::Delete(PathBuf)` and routes it to `SweepLoomApp::request_delete(&[path])`.
- Adds `Pending::Delete { targets, sizes, mode, notes }`; `notes` lists skipped roots in the confirmation.
- Keeps `request_delete(&mut self, paths: &[PathBuf])` as the single preparation entry point.

- [ ] **Step 1: Write failing routing and mixed-selection tests**

```rust
#[test]
fn cleanup_delete_action_opens_permanent_confirmation() {
    let mut app = crate::app::for_tests();
    let home = app.locations.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("cleanup-delete.bin");
    std::fs::write(&path, b"old").unwrap();
    app.path_action(PathAction::Delete(path.clone()));
    assert!(matches!(
        app.disk_actions.pending,
        Some(pending::Pending::Delete { mode: DeleteMode::Standard, .. })
    ));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_invalid_root_does_not_discard_valid_delete_targets() {
    let mut app = crate::app::for_tests();
    let home = app.locations.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("valid.bin");
    std::fs::write(&path, b"old").unwrap();
    app.request_delete(&[home.clone(), path]);
    let Some(pending::Pending::Delete { targets, notes, .. }) = &app.disk_actions.pending else {
        panic!("valid target must survive a mixed selection");
    };
    assert_eq!(targets.len(), 1);
    assert_eq!(notes.len(), 1);
    std::fs::remove_dir_all(home).unwrap();
}
```

- [ ] **Step 2: Run the tests and verify failure**

Run: `CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui disk_delete --locked -- --test-threads=4`
Expected: FAIL because `PathAction::Delete` and confirmation notes do not exist.

- [ ] **Step 3: Add the minimal routing and partial preparation**

Add the enum variant and match arm, add a separated `Permanently delete…` item to the shared filesystem context menu, and add the same danger button beside Trash in `disk_toolbar::toolbar`. The button uses the existing `ready` guard and calls `app.request_delete(paths)`.

Change `request_delete` to collect preparation errors into `notes`, continue preparing other roots, and only return without a dialog when no valid targets remain. Pass notes into `Pending::Delete`; include them in its `Dialog.notes` so skipped roots are visible before confirmation.

- [ ] **Step 4: Run focused tests**

Run: `CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui disk_delete --locked -- --test-threads=4`
Expected: all permanent-deletion and dialog tests PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/disk_actions.rs apps/sweeploom-gui/src/disk_toolbar.rs apps/sweeploom-gui/src/disk_delete.rs apps/sweeploom-gui/src/disk_pending.rs apps/sweeploom-gui/src/disk_delete_tests.rs
git commit -m "Add permanent deletion to Cleanup selections"
```

### Task 2: Add a truthful What can I do? assessment

**Files:**
- Create: `apps/sweeploom-gui/src/disk_assessment.rs`
- Create: `apps/sweeploom-gui/src/disk_assessment_tests.rs`
- Modify: `apps/sweeploom-gui/src/disk_actions.rs`
- Modify: `apps/sweeploom-gui/src/screens/review.rs`
- Modify: `apps/sweeploom-gui/src/screens/review_tests.rs`

**Interfaces:**
- Produces `ActionAvailability { available: bool, reason: String }`.
- Produces `Assessment { clean: ActionAvailability, trash: ActionAvailability, delete: ActionAvailability }`.
- Produces `assess(candidate: &Candidate, home: &Path) -> Assessment` using existing `can_clean`, `prepare_trash`, and `prepare_delete` decisions.
- Adds `disk_actions::assessment_panel(app: &SweepLoomApp, ui: &mut egui::Ui, paths: &[PathBuf])`.

- [ ] **Step 1: Write failing assessment tests**

Use real temporary files under the fixture home. Cover a generated safe row, an inspect-only row, a protected root, and a mixed selection. Required assertions:

```rust
assert!(generated.clean.available);
assert!(!inspect.clean.available);
assert!(inspect.trash.available);
assert!(inspect.delete.available);
assert!(inspect.clean.reason.contains("not generated"));
assert!(!protected.delete.available);
assert!(!protected.trash.available);
```

Also test that a generated Git/active-process blocker explains Clean but does not mark an otherwise eligible manual file as protected.

- [ ] **Step 2: Run tests and verify failure**

Run: `CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui disk_assessment --locked -- --test-threads=4`
Expected: FAIL because the assessment module does not exist.

- [ ] **Step 3: Implement the read-only model and panel**

`assess` returns three independent decisions. Clean uses the existing generated policy and blocker text. Trash and permanent deletion call their existing prepare functions; their error strings become reasons, not new policy. No filesystem mutation occurs in assessment.

In Project output, place a collapsed `What can I do?` header below the toolbar when selection is non-empty. Its body shows counts/bytes for each available action, followed by one collapsible section per selected row. Each row lists Clean generated, Recycle Bin, and Permanently delete with its reason. Expand headers lazily so a closed panel does not canonicalize paths every frame.

- [ ] **Step 4: Run focused tests and UI tests**

Run: `CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui disk_assessment --locked -- --test-threads=4`
Run: `CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui review --locked -- --test-threads=4`
Expected: all assessment and existing review tests PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/disk_assessment.rs apps/sweeploom-gui/src/disk_assessment_tests.rs apps/sweeploom-gui/src/disk_actions.rs apps/sweeploom-gui/src/screens/review.rs apps/sweeploom-gui/src/screens/review_tests.rs
git commit -m "Explain available Cleanup deletion actions"
```

### Task 3: Verify and deliver the real window

**Files:**
- Modify if needed: `docs/CLEANUP.md`

- [ ] **Step 1: Run repository checks**

```bash
rustfmt +stable-x86_64-pc-windows-gnu --edition 2024 apps/sweeploom-gui/src/disk_actions.rs apps/sweeploom-gui/src/disk_toolbar.rs apps/sweeploom-gui/src/disk_delete.rs apps/sweeploom-gui/src/disk_pending.rs apps/sweeploom-gui/src/disk_delete_tests.rs apps/sweeploom-gui/src/disk_assessment.rs apps/sweeploom-gui/src/disk_assessment_tests.rs apps/sweeploom-gui/src/screens/review.rs apps/sweeploom-gui/src/screens/review_tests.rs
git diff --check
powershell -NoProfile -File scripts/check-lines.ps1
CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu test --workspace --locked -- --test-threads=4
```

Expected: no formatting errors, no line-budget violations, and zero failed tests.

- [ ] **Step 2: Update behavior documentation and commit**

Document that Project output offers Clean generated, recoverable Trash, confirmed Standard/Fast permanent deletion, and per-action explanations. Native managed objects retain native operations. Commit only this plan, documentation, and the Cleanup changes; never stage the unrelated OSV work.

- [ ] **Step 3: Build and restart**

Stop only `sweeploom-gui.exe`, then run:

```bash
CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu build --release --locked -p sweeploom-gui
```

Start `target/release/sweeploom-gui.exe`, verify its window remains responsive, and inspect Cleanup → Output. Verify the new permanent action, Standard/Fast confirmation, mixed-selection notes, assessment panel, background progress, and table scrolling. Do not test destructive actions on user documents; use only temporary fixtures.
