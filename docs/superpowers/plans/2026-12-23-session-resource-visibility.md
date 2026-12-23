# Session Resource Visibility Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show per-session disk, network and GPU load, open Inspector Network on Sankey, clarify open-file observations, and remove duplicate package/advisory text.

**Architecture:** Reuse `ProcessSnapshotSet`, `FlowHistory`, and `HostNow::reading.gpu`; derive values in a pure `session_resources` module and inject them into the existing cached session board. Keep Sankey rendering unchanged, count open paths once per completed disk batch, and sanitize duplicate presentation data without changing OSV queries.

**Tech Stack:** Rust, eframe/egui, egui_extras, existing sweeploom-process/network/hostperf/procio/osv crates, cargo test/clippy/fmt.

## Global Constraints

- Reuse existing samplers and histories; do not add another system-wide polling loop.
- Never display cumulative disk bytes as a current rate.
- Zero means measured zero; an em dash means unsupported, unavailable, or not warmed up.
- Access mode is not file activity. Frequency means observations per completed Inspector refresh only.
- Do not add or remove unrelated untracked `audit/` or `docs/superpowers/plans/2026-12-22-applydjinn-focused-marketplace.md` content.
- Commit without co-authors; keep changes on `main` as requested.

---

### Task 1: Pure session resource aggregation

**Files:**
- Create: `apps/sweeploom-gui/src/screens/session_resources.rs`
- Create: `apps/sweeploom-gui/src/screens/session_resources_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/mod.rs`
- Modify: `apps/sweeploom-gui/src/app.rs`
- Modify: `apps/sweeploom-gui/src/app_build.rs`
- Modify: `apps/sweeploom-gui/src/app_install.rs`

**Interfaces:**
- Consumes: `LiveSession`, `FlowHistory`, `GpuNow`, consecutive `ProcessSnapshotSet::captured_at` values.
- Produces: `disk_rate(&LiveSession, Option<Duration>) -> Option<(f64, f64)>`, `network_rate(&LiveSession, &FlowHistory) -> Option<(f64, f64)>`, `gpu_rate(&LiveSession, Option<&GpuNow>) -> Option<f32>`, and `sum_rate(&[Option<(f64, f64)>]) -> Option<(f64, f64)>`.

- [ ] **Step 1: Write failing aggregation tests**

Test disk elapsed-time division, zero elapsed time, open-flow down/up sums, unavailable network rates, PID-based GPU sums, missing GPU, and all-or-nothing grouped rates. Example assertions:

```rust
let session = session_with(&[key(7)], 2_000_000, 1_000_000);
assert_eq!(disk_rate(&session, Some(Duration::from_secs(2))), Some((1_000_000.0, 500_000.0)));
assert_eq!(disk_rate(&session, None), None);
assert_eq!(gpu_rate(&session, Some(&gpu)), Some(37.5));
assert_eq!(sum_rate(&[Some((10.0, 2.0)), None]), None);
```

- [ ] **Step 2: Run tests and verify RED**

Run: `cargo test -p sweeploom-gui session_resources -- --test-threads=4`
Expected: compilation failure because `session_resources` does not exist.

- [ ] **Step 3: Implement the pure module and sample interval**

Use saturating finite non-negative rates. Network iterates only open records whose owner is a session member; when byte rates are unavailable return `None`, when no open flows exist return measured zero. GPU sums `GpuProc::total_pct` for PIDs belonging to session keys. Store `sample_period: Option<Duration>` in `SweepLoomApp`, initialized to `None`; in `install_snapshot`, derive it from the previous and new `captured_at` before replacing the snapshot.

- [ ] **Step 4: Run tests and verify GREEN**

Run: `cargo test -p sweeploom-gui session_resources -- --test-threads=4`
Expected: all session resource tests pass.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/screens/session_resources.rs apps/sweeploom-gui/src/screens/session_resources_tests.rs apps/sweeploom-gui/src/screens/mod.rs apps/sweeploom-gui/src/app.rs apps/sweeploom-gui/src/app_build.rs apps/sweeploom-gui/src/app_install.rs
git commit -m "Aggregate live session resource rates"
```

### Task 2: Resource columns and Overview details

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/session_rows.rs`
- Modify: `apps/sweeploom-gui/src/screens/session_rows_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/session_board.rs`
- Modify: `apps/sweeploom-gui/src/screens/sessions.rs`
- Modify: `apps/sweeploom-gui/src/screens/session_fills.rs`
- Modify: `apps/sweeploom-gui/src/screens/overview_list.rs`
- Modify: `apps/sweeploom-gui/src/vitals/state.rs`

**Interfaces:**
- Consumes: Task 1 resource functions and `SweepLoomApp::sample_period`.
- Produces: `SessionRow::{disk,network,gpu}` optional values and equivalent summed fields on `Line::Group`; existing `session_label::row` remains responsible for labels only.

- [ ] **Step 1: Write failing presentation tests**

Extend `session_rows_tests.rs` so a two-launch group with disk `(10,2)` and `(20,3)`, network `(5,1)` and `(7,4)`, and GPU `2.0` and `3.5` displays sums `(30,5)`, `(12,5)`, and `5.5`. A missing member metric makes that group metric `None`. Add a board test proving sample changes rebuild resource values while line sorting does not rebuild rows.

- [ ] **Step 2: Run tests and verify RED**

Run: `cargo test -p sweeploom-gui session_rows -- --test-threads=4`
Expected: compilation failure for missing resource fields.

- [ ] **Step 3: Add fields and UI columns**

Add `disk_secs`, `flows`, and `gpu` to `BoardView`; after `session_label::row`, populate resource fields with Task 1 functions. Add non-sorting Disk, Network, GPU headers/cells after CPU. Disk primary text is total bytes/s and secondary text `R … · W …`; Network is `↓ …/s` with `↑ …/s` below; GPU is percent or em dash. Sum grouped options only when every member is known. Enable GPU sampling for `Nav::Sessions`. Overview heavy rows add CPU and disk text while Opportunities rows remain unchanged.

- [ ] **Step 4: Run focused tests and verify GREEN**

Run: `cargo test -p sweeploom-gui session_ -- --test-threads=4`
Expected: session row, board, fill, pressure, and click tests pass.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/screens/session_rows.rs apps/sweeploom-gui/src/screens/session_rows_tests.rs apps/sweeploom-gui/src/screens/session_board.rs apps/sweeploom-gui/src/screens/sessions.rs apps/sweeploom-gui/src/screens/session_fills.rs apps/sweeploom-gui/src/screens/overview_list.rs apps/sweeploom-gui/src/vitals/state.rs
git commit -m "Show disk network and GPU per session"
```

### Task 3: Discoverable Sankey with preserved flow links

**Files:**
- Modify: `apps/sweeploom-gui/src/netview/mod.rs`
- Modify: `apps/sweeploom-gui/src/netview/toolbar.rs`
- Modify: `apps/sweeploom-gui/src/inspect/mod.rs`
- Modify: `apps/sweeploom-gui/src/netview/flows_ui_tests.rs`

**Interfaces:**
- Consumes: existing `sankey_view::show`, `FlowHistory`, and `ModalNet`.
- Produces: fresh Network tabs default to `ModalView::Map`; `open_flow` and `open_filtered` force `ModalView::Flows`.

- [ ] **Step 1: Write failing navigation tests**

Assert `ModalNet::default().view == ModalView::Map`; after `open_flow`, the selected flow remains set and view is Flows; after `open_filtered`, filter/listeners remain set and view is Flows. Assert the toolbar includes `Sankey` and `Flows`.

- [ ] **Step 2: Run tests and verify RED**

Run: `cargo test -p sweeploom-gui netview::flows_ui_tests -- --test-threads=4`, then `cargo test -p sweeploom-gui inspect::contract_tests -- --test-threads=4`.
Expected: default view assertion and label assertion fail.

- [ ] **Step 3: Change only view selection and labels**

Set `ModalView::Map` as the default enum variant, label it `Sankey`, and explicitly choose Flows in direct flow/filter openers. Do not modify Sankey layout, model, history, or hit testing.

- [ ] **Step 4: Run tests and verify GREEN**

Run: `cargo test -p sweeploom-gui netview -- --test-threads=4`
Expected: all network model, map, click, flow, and toolbar tests pass.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/netview/mod.rs apps/sweeploom-gui/src/netview/toolbar.rs apps/sweeploom-gui/src/inspect/mod.rs apps/sweeploom-gui/src/netview/flows_ui_tests.rs
git commit -m "Open Inspector network Sankey by default"
```

### Task 4: Open-file observations and duplicate suppression

**Files:**
- Modify: `apps/sweeploom-gui/src/inspect/disk_job.rs`
- Modify: `apps/sweeploom-gui/src/inspect/disk_job_tests.rs`
- Modify: `apps/sweeploom-gui/src/inspect/disk_tree.rs`
- Modify: `apps/sweeploom-gui/src/inspect/disk_tree_tests.rs`
- Modify: `apps/sweeploom-gui/src/inspect/disk_state.rs`
- Modify: `apps/sweeploom-gui/src/inspect/disk_rows.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_packages.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_markdown.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_detail.rs`

**Interfaces:**
- Consumes: completed `DiskJob` listings, current `OpenFile` paths/access, `Report::packages`, advisory summary/description.
- Produces: `DiskJob::observation(&Path) -> Option<(usize, usize)>`, `Row::{seen,refreshes}`, and `markdown::blocks_without_summary(description, summary)`.

- [ ] **Step 1: Write failing observation and dedupe tests**

For one completed batch where two processes share `a.bin` and one opens `b.bin`, assert `a.bin == (1,1)` and `b.bin == (1,1)`; after a second completed batch retaining only `a.bin`, assert `a.bin == (2,2)` and `b.bin == (1,2)`. Add package-row test with two identical `Package` values producing one row. Add Markdown test where the summary heading and paragraph repeat `hit.summary`, followed by a distinct Impact paragraph, producing only Impact content.

- [ ] **Step 2: Run tests and verify RED**

Run: `cargo test -p sweeploom-gui disk_ -- --test-threads=4`, then `cargo test -p sweeploom-gui advisories_ -- --test-threads=4`.
Expected: missing observation API, duplicate rows, and repeated text failures.

- [ ] **Step 3: Implement bounded observations and presentation cleanup**

At `DiskJob::finish`, increment refresh count once and update seen counts from the deduplicated union of current readable file paths. Keep only paths seen in the latest scope/listings. Merge observation data in `disk_state::collect`/`disk_tree::group`; draw one secondary line `seen N/M refreshes` with a tooltip explaining its limited meaning. Align file indentation and remove redundant pills. Deduplicate package rows by `(ecosystem,name,version,source)` and count unique rows in the toolbar. Filter repeated leading summary blocks and consecutive identical Markdown blocks; pass the summary from `advisories_detail`.

- [ ] **Step 4: Run focused tests and verify GREEN**

Run: `cargo test -p sweeploom-gui inspect::disk -- --test-threads=4`, then `cargo test -p sweeploom-gui advisories_ -- --test-threads=4`.
Expected: all disk-tree/job and advisory tests pass.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/inspect/disk_job.rs apps/sweeploom-gui/src/inspect/disk_job_tests.rs apps/sweeploom-gui/src/inspect/disk_tree.rs apps/sweeploom-gui/src/inspect/disk_tree_tests.rs apps/sweeploom-gui/src/inspect/disk_state.rs apps/sweeploom-gui/src/inspect/disk_rows.rs apps/sweeploom-gui/src/screens/advisories_packages.rs apps/sweeploom-gui/src/screens/advisories_markdown.rs apps/sweeploom-gui/src/screens/advisories_detail.rs
git commit -m "Clarify file observations and remove duplicate text"
```

### Task 5: Full verification and fresh release

**Files:**
- Verify all files above; no feature changes unless a verification failure identifies a defect.

**Interfaces:**
- Consumes: completed Tasks 1–4.
- Produces: tested `target/release/sweeploom-gui.exe`, a running fresh process, and published `origin/main`.

- [ ] **Step 1: Run GUI tests and static checks**

Run: `cargo test -p sweeploom-gui -- --test-threads=4`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `git diff --check`.
Expected: all tests pass, no formatting/diff errors, no Clippy warnings.

- [ ] **Step 2: Build release**

Run: `cargo build --release -p sweeploom-gui`
Expected: successful build of `target/release/sweeploom-gui.exe`.

- [ ] **Step 3: Publish and launch the exact fresh executable**

Review `git status --short`, commit any remaining plan/feature files without co-authors, and run `git push origin main`. Stop only running SweepLoom GUI instances, start the absolute release path, then verify its process `Path`, `Responding=True`, and `MainWindowTitle=SweepLoom`.

- [ ] **Step 4: Final consistency check**

Confirm `git status --short` contains only the two pre-existing untracked paths, `origin/main` equals local `HEAD`, and the running executable path is the fresh release binary. Report metrics added, test results, commit/push state, and launch state without claiming physical resource measurements beyond what the OS exposes.
