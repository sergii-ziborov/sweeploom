# Space Map Navigation and Recursive OSV Discovery Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Allow clicks into every rendered directory and make project OSV checks include nested project roots.

**Architecture:** Reuse the existing treemap zoom action and bounded project-discovery walk. Change only zoom eligibility and root assembly; retain existing navigation, duplicate suppression, limits, and report generation.

**Tech Stack:** Rust 1.97.1, eframe/egui, Cargo workspace tests.

## Global Constraints

- Do not change the visual design or public interfaces.
- Keep existing discovery limits and generated/dependency-directory exclusions.
- Do not follow symlinks or add unbounded recursion.
- Defer branch deletion and publication until the owner inspects the corrected build.
- Execute inline; do not dispatch subagents.

---

### Task 1: Depth-2 Space Map Navigation

**Files:**
- Modify: `apps/sweeploom-gui/src/disks/treemap.rs:116-131`
- Test: `apps/sweeploom-gui/src/disks/views_tests.rs:113-142`

**Interfaces:**
- Consumes: `treemap::layout(&SNode, Rect) -> Vec<Tile>` and existing `Act::Zoom(Option<PathBuf>)`.
- Produces: `Tile::zoomable == true` for every real directory node with children, independent of depth.

- [ ] **Step 1: Write the failing test**

Add to `views_tests.rs`:

```rust
#[test]
fn every_rendered_directory_with_children_can_be_opened() {
    let tree = fake_tree(&Hints::default());
    let frame = Rect::from_min_max(pos2(0.0, 0.0), pos2(900.0, 500.0));
    let tiles = treemap::layout(&tree.root, frame);
    let nested = tiles
        .iter()
        .find(|tile| tile.depth == 2 && tile.name == "me")
        .unwrap();
    assert!(nested.zoomable, "a depth-2 directory must open on click");
    assert!(tiles.iter().any(|tile| tile.name == "Public" && !tile.zoomable));
    assert!(tiles.iter().any(|tile| tile.kind == TileKind::File && !tile.zoomable));
}
```

- [ ] **Step 2: Run the test and verify the current failure**

Run with the GNU/MinGW environment:

```bash
export PATH="$USERPROFILE/.cargo/bin:$USERPROFILE/scoop/apps/mingw/current/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui every_rendered_directory_with_children_can_be_opened --locked
```

Expected: FAIL at `assert!(nested.zoomable)` because `tile_of` currently requires `depth == 1`.

- [ ] **Step 3: Implement the minimal eligibility change**

In `treemap.rs`, replace the `zoomable` expression with:

```rust
        zoomable: item.kind == TileKind::Dir
            && item.node.is_some_and(|node| !node.kids.is_empty()),
```

- [ ] **Step 4: Run the focused test and verify it passes**

Run the command from Step 2. Expected: PASS, one test passed.

- [ ] **Step 5: Commit the navigation fix**

```bash
git add apps/sweeploom-gui/src/disks/treemap.rs apps/sweeploom-gui/src/disks/views_tests.rs docs/superpowers/plans/2026-12-21-space-map-osv-recursion.md
git commit -m "Open nested folders from the space map"
```

### Task 2: Include Nested Projects in OSV Checks

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/advisories_job.rs:43-59`
- Test: `apps/sweeploom-gui/src/screens/advisories_job_tests.rs:47-62`

**Interfaces:**
- Consumes: `discover_projects_with`, `sweeploom_osv::has_lockfile`, and `has_marker`.
- Produces: `project_roots` returns the selected project plus every distinct discovered nested root, or the selected folder alone when nothing is found.

- [ ] **Step 1: Replace the outdated isolation test with nested-project coverage**

Replace `a_folder_with_a_lockfile_or_a_marker_is_checked_alone` with:

```rust
#[test]
fn a_project_is_checked_together_with_nested_projects() {
    let scratch = Scratch::new("nested");
    let locked = scratch.project("locked", &["Cargo.lock"]);
    let locked_inner = scratch.project("locked/inner", &["Cargo.toml"]);
    let marked = scratch.project("marked", &[".git"]);
    let marked_inner = scratch.project("marked/inner", &["Cargo.toml"]);
    let calls = Cell::new(0);
    let spy = |dir: &Path| {
        calls.set(calls.get() + 1);
        discover(dir)
    };
    assert_eq!(
        project_roots(&locked, &spy),
        vec![locked, locked_inner]
    );
    assert_eq!(
        project_roots(&marked, &spy),
        vec![marked, marked_inner]
    );
    assert_eq!(calls.get(), 2, "each selected folder is discovered once");
}
```

- [ ] **Step 2: Run the test and verify the current failure**

```bash
export PATH="$USERPROFILE/.cargo/bin:$USERPROFILE/scoop/apps/mingw/current/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui a_project_is_checked_together_with_nested_projects --locked
```

Expected: FAIL because discovery is not called and each result contains only the outer folder.

- [ ] **Step 3: Implement root discovery and duplicate suppression**

Replace `project_roots` with:

```rust
pub(super) fn project_roots(
    folder: &Path,
    discover: &dyn Fn(&Path) -> Vec<PathBuf>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if sweeploom_osv::has_lockfile(folder) || has_marker(folder) {
        roots.push(folder.to_path_buf());
    }
    for found in discover(folder) {
        if !roots.contains(&found) {
            roots.push(found);
        }
    }
    if roots.is_empty() {
        roots.push(folder.to_path_buf());
    }
    roots
}
```

Update the function documentation to state that discovery also runs for a selected project.

- [ ] **Step 4: Run focused and related tests**

```bash
export PATH="$USERPROFILE/.cargo/bin:$USERPROFILE/scoop/apps/mingw/current/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui screens::advisories --locked
cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-osv project_many --locked
```

Expected: all selected tests PASS, including existing nested-root package attribution tests.

- [ ] **Step 5: Commit the recursive discovery fix**

```bash
git add apps/sweeploom-gui/src/screens/advisories_job.rs apps/sweeploom-gui/src/screens/advisories_job_tests.rs
git commit -m "Check nested projects with OSV"
```

### Task 3: Integrated Verification and Owner Preview

**Files:**
- Verify all modified files; no new production files.

**Interfaces:**
- Consumes: both corrected behaviors on branch `build2`.
- Produces: a tested release build running for owner review.

- [ ] **Step 1: Run formatting and architecture checks**

```bash
export PATH="$USERPROFILE/.cargo/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu fmt --all -- --check
powershell.exe -NoProfile -ExecutionPolicy Bypass -File ./scripts/check-lines.ps1
```

Expected: formatting produces no diff and every tracked file/function stays within the configured budgets.

- [ ] **Step 2: Run the full locked workspace suite**

```bash
export PATH="$USERPROFILE/.cargo/bin:$USERPROFILE/scoop/apps/mingw/current/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu test --workspace --locked
```

Expected: exit code 0 and no failed tests.

- [ ] **Step 3: Stop the old preview, rebuild, and launch the corrected release**

```bash
powershell.exe -NoProfile -Command 'Stop-Process -Name sweeploom-gui -ErrorAction SilentlyContinue'
export PATH="$USERPROFILE/.cargo/bin:$USERPROFILE/scoop/apps/mingw/current/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu build --release -p sweeploom-gui --locked
export PATH="$USERPROFILE/.rustup/toolchains/stable-x86_64-pc-windows-gnu/bin:$PATH"
./target/release/sweeploom-gui.exe
```

Expected: a running `sweeploom-gui` process with main-window title `SweepLoom` and `Responding == True`.

- [ ] **Step 4: Wait for owner approval before repository cleanup**

The owner checks nested-folder clicks and recursive OSV results. Only after approval, fast-forward `main` to `build2`, push without adding co-author trailers, and remove old local branches according to the confirmed seven-day scope.
