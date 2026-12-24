# Startup and Services Workspace Redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Startup and Services readable, polished, compact inventory workspaces without changing their real data or safety behavior.

**Architecture:** Reuse the existing collectors and row collectors. Add shared presentation primitives in `inventory_view.rs`, screen-specific summaries/tables in `startup.rs` and `services.rs`, and bounded two-tab detail windows in the existing detail modules.

**Tech Stack:** Rust, eframe/egui, egui_extras virtualized tables, existing SweepLoom theme and widgets.

## Global Constraints

- Preserve exact executable-path matching for Startup and PID matching for Services.
- Never sum shared service-host resources per service.
- Keep missing metrics as `—`; do not invent values or descriptions.
- Preserve search, grouping, stable sorting, refresh, details, process inspection, and file-location actions.
- No startup/service mutation controls and no new dependencies.
- Support 620×512 and 1114×770 content viewports without page overflow.

---

### Task 1: Shared presentation and truthful grouped rows

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/inventory_view.rs`
- Modify: `apps/sweeploom-gui/src/screens/startup_rows.rs`
- Modify: `apps/sweeploom-gui/src/screens/services_rows.rs`
- Test: `apps/sweeploom-gui/src/screens/startup_tests.rs`
- Test: `apps/sweeploom-gui/src/screens/services_tests.rs`

**Interfaces:**
- Produces: `view::summary(ui, &[crate::widgets::StatTile])`, `view::group_header(ui, title, count)`, and `view::DetailTab::{Overview, Resources}`.
- Produces: `startup_rows::display_name(&StartupEntry) -> String`.
- Changes: `StartupLine::Group(String)` to `StartupLine::Group { title: String, count: usize }`.

- [x] **Step 1: Write failing grouping/display-name tests**

Add tests asserting that source groups do not repeat under name sorting, each group has its true count, and a scheduled-task path uses only its final readable component:

```rust
let lines = lines(&rows, StartupGroup::Source, Sort { col: Col::Name, desc: false });
let groups: Vec<_> = lines.iter().filter_map(|line| match line {
    StartupLine::Group { title, count } => Some((title.as_str(), *count)),
    _ => None,
}).collect();
assert_eq!(groups, vec![("Registry · Run", 2), ("Scheduled task", 1)]);
assert_eq!(display_name(&task), "GoogleUpdaterTaskUser");
```

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui startup_rows::tests`
Expected: FAIL because the new group shape/helper do not exist.

- [x] **Step 2: Implement grouped rows and readable names**

Sort by the selected group key before the requested column, compute counts from the ordered rows, and emit:

```rust
StartupLine::Group { title: title.to_owned(), count }
```

Implement `display_name` by using the last `\\`-separated task component, removing a trailing GUID beginning at `{`, trimming trailing `-_: `, and falling back to the original name if empty. Keep the full source ID and command available in details.

Run the Task 1 test command again. Expected: PASS.

- [x] **Step 3: Add shared presentation primitives**

Add:

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DetailTab { #[default] Overview, Resources }

pub(super) fn summary(ui: &mut egui::Ui, tiles: &[crate::widgets::StatTile]) {
    let _ = crate::widgets::tile_grid(ui, tiles, 142.0, 108.0, |ui, tile, size| {
        crate::widgets::stat_tile(ui, tile, size, false)
    });
}

pub(super) fn group_header(ui: &mut egui::Ui, title: &str, count: usize) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).strong());
        crate::widgets::pill(ui, &count.to_string(), crate::theme::Tone::Muted);
    });
}
```

Add a shared detail-tab selector using `crate::widgets::segmented`.

Run: `cargo +1.97.1-x86_64-pc-windows-gnu check -p sweeploom-gui`
Expected: only call-site errors for the intentionally changed `StartupLine` shape, resolved in Task 2.

- [ ] **Step 4: Commit the shared model changes**

```bash
git add apps/sweeploom-gui/src/screens/inventory_view.rs apps/sweeploom-gui/src/screens/startup_rows.rs apps/sweeploom-gui/src/screens/services_rows.rs apps/sweeploom-gui/src/screens/startup_tests.rs apps/sweeploom-gui/src/screens/services_tests.rs
git commit -m "Refine inventory grouping and presentation primitives"
```

### Task 2: Summary cards and compact inventory tables

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/startup.rs`
- Modify: `apps/sweeploom-gui/src/screens/services.rs`
- Modify: `apps/sweeploom-gui/src/screens/inventory_render_tests.rs`

**Interfaces:**
- Consumes: `view::summary`, `view::group_header`, `startup_rows::display_name`, and the new `StartupLine::Group` fields from Task 1.
- Preserves: existing `Sort`, `InventoryCache`, and selected-ID behavior.

- [x] **Step 1: Write failing render assertions**

Extend `inventories_fit_and_scroll_at_the_smallest_and_wide_sizes` to require summary labels and group counts, and require that raw commands are absent from the primary Startup table:

```rust
assert!(text.contains(if nav == Nav::Startup { "Enabled" } else { "Automatic start" }));
assert!(text.contains("Running"));
assert!(!text.contains("--background"));
```

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventories_fit_and_scroll_at_the_smallest_and_wide_sizes -- --exact`
Expected: FAIL against the old tables.

- [x] **Step 2: Add Startup summary and simplify its table**

Build four `StatTile`s from the complete report: `Entries`, `Enabled`, `Running now`, and `Disabled`. Use `Glyph::Overview`, `Glyph::History`, `Glyph::Cpu`, and `Glyph::Settings` respectively, with neutral/accent/ok/warn tones supported by the theme.

Use a 52 px row with two readable lines in the name and secondary cells. The primary cell contains `display_name` and a short description or executable file name. Remove the raw command and Network column. Keep Source/Scope, State, CPU, Memory, and wide Disk. Render group headers with their counts and a neutral background rather than accent-colored full rows.

- [x] **Step 3: Add Services summary and simplify its table**

Build four tiles from the complete report: `Services`, `Running`, `Stopped`, and `Automatic start`. Use the existing status enum and start type for counts.

Use a 52 px row with two readable lines for Display name/internal name and Start/PID, plus State, CPU, Memory, and wide Disk. Remove Network from the table; keep it in Resources. Keep host-total hover/caveat behavior. Render status/host groups with counts.

- [x] **Step 4: Run table and layout tests**

Run:

```bash
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventory
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui startup_rows::tests
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui services_rows::tests
```

Expected: all PASS, including both viewport sizes and independent trailing table scrolling.

- [ ] **Step 5: Commit the screen redesign**

```bash
git add apps/sweeploom-gui/src/screens/startup.rs apps/sweeploom-gui/src/screens/services.rs apps/sweeploom-gui/src/screens/inventory_render_tests.rs
git commit -m "Polish Startup and Services workspaces"
```

### Task 3: Bounded two-tab details and final verification

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/startup_detail.rs`
- Modify: `apps/sweeploom-gui/src/screens/service_detail.rs`
- Modify: `apps/sweeploom-gui/src/screens/inventory_view.rs`
- Modify: `apps/sweeploom-gui/src/screens/inventory_render_tests.rs`

**Interfaces:**
- Consumes: `view::DetailTab` and its selector from Task 1.
- Adds: `detail_tab: view::DetailTab` to both screen UI state structs.

- [x] **Step 1: Write failing detail-tab tests**

Select a fixture item and assert the default details contain `Overview` and `Resources`, do not use the raw source ID as the window heading, and switching to Resources reveals `Current process resources` / `Current host resources` while preserving shared-host wording.

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui details_ -- --nocapture`
Expected: FAIL because the old windows have no tabs.

- [x] **Step 2: Implement Startup details**

Use the readable item name as the window title, status/source chips, and a short read-only note. Constrain the window to the current screen with 48 px outer margin and use internal scrolling.

Overview contains description, source/scope/state, source ID, executable, and wrapped command in a separate card. Resources contains `view::resources`. Keep Open Process and the platform reveal action at the bottom.

- [x] **Step 3: Implement Service details**

Use display name as the window title, with status/start-type chips. Overview contains description/explanation, internal name, PID, account, dependencies, and wrapped command. Resources contains host resources and the shared-host warning when applicable. Keep Open Host Process at the bottom.

- [ ] **Step 4: Run automated verification**

Run:

```bash
cargo +1.97.1-x86_64-pc-windows-gnu fmt --all -- --check
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventory
cargo +1.97.1-x86_64-pc-windows-gnu clippy --workspace --all-targets -- -D warnings
cargo +1.97.1-x86_64-pc-windows-gnu test --workspace -- --test-threads=1
cargo +1.97.1-x86_64-pc-windows-gnu build --release -p sweeploom-gui --bin sweeploom-gui
```

Expected: formatting clean, no Clippy warnings, all workspace tests pass, release exits 0.

- [x] **Step 5: Inspect live UI and commit**

Build and launch the current debug executable. Inspect Startup and Services at normal and minimum sizes, open both detail types, switch tabs, scroll long lists, and verify the window remains responsive. Capture screenshots for review.

Then commit:

```bash
git add apps/sweeploom-gui/src/screens/startup_detail.rs apps/sweeploom-gui/src/screens/service_detail.rs apps/sweeploom-gui/src/screens/inventory_view.rs apps/sweeploom-gui/src/screens/inventory_render_tests.rs apps/sweeploom-gui/src/screens/startup.rs apps/sweeploom-gui/src/screens/services.rs
git commit -m "Redesign Startup and Services details"
```

Finally launch the fresh release, verify `HEAD == origin/main` after `git push origin main`, and report the actual test/build results and process ID.
