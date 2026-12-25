# Startup and Services UI Consistency Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Startup and Services visually native to SweepLoom and make real inventory rows easier to recognize and scan.

**Architecture:** Keep the existing collectors and sorting pipeline. Add pure Startup presentation helpers, shared row primitives and a focused `inventory_detail.rs` modal shell that reuses Inspector surfaces and widgets without entering process/session scope machinery.

**Tech Stack:** Rust, eframe/egui, egui_extras, existing SweepLoom theme, icons, brand and widgets.

## Global Constraints

- Preserve exact executable-path matching for Startup and PID matching for Services.
- Never sum shared service-host resources per service; missing metrics remain `—`.
- No startup/service mutation controls and no new dependencies.
- Raw names, source IDs and commands remain available in details.
- Support 620×512 and 1114×770 content viewports without page overflow.
- Do not add an executable metadata collector or icon cache in this pass.

---

### Task 1: Recognizable rows and truthful groups

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/startup_rows.rs`
- Modify: `apps/sweeploom-gui/src/screens/startup_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/inventory_view.rs`
- Modify: `apps/sweeploom-gui/src/screens/startup.rs`
- Modify: `apps/sweeploom-gui/src/screens/services.rs`
- Test: `apps/sweeploom-gui/src/screens/inventory_render_tests.rs`

**Interfaces:**
- Produces: `startup_rows::subtitle(&StartupRow) -> String` and `startup_rows::secondary_label(StartupGroup) -> &'static str`.
- Changes: `StartupLine::Group { title, count }` to `StartupLine::Group { title, count, running }`.
- Produces: `inventory_view::primary_cell(ui, Glyph, title, subtitle, hover)` and `inventory_view::state(ui, text, Tone)`.

- [x] **Step 1: Write failing presentation tests**

Add assertions equivalent to:

```rust
assert_eq!(display_name(&task("GoogleUpdaterTaskUser160.0.8193.0")), "Google Updater");
assert_eq!(display_name(&entry("ai.plaud.desktop.plaud")), "Plaud");
assert_eq!(subtitle(&row_with_generic_description("helper.exe")), "helper.exe");
assert_eq!(secondary_label(StartupGroup::Source), "Scope");
assert_eq!(secondary_label(StartupGroup::Scope), "Source");
```

Extend the existing group assertion to require `running` alongside `count`. Extend the render test to require the dynamic `Scope` label and the executable subtitle.

- [x] **Step 2: Run the focused tests and confirm the new assertions fail**

Run:

```bash
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui startup_rows::tests -- --test-threads=1
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventory_render_tests -- --test-threads=1
```

Expected: compilation or assertion failure on the new helpers/group fields.

- [x] **Step 3: Implement pure presentation helpers**

Implement `display_name` in this order: take the final path component, remove a GUID suffix, for `StartupSource::ScheduledTask` remove a trailing dotted numeric version and the adjacent updater-specific `TaskUser` suffix, split acronym/CamelCase boundaries, collapse whitespace, and title-case a reverse-DNS final component. Preserve the original name as the empty-result fallback.

Implement `subtitle` so descriptions beginning with `Starts from ` are treated as generic; then use the executable file name, meaningful description, compact path or source label in that order. Implement the group running count from `row.process.is_some()`.

- [x] **Step 4: Apply shared row visuals**

`primary_cell` paints a 22 px theme-colored glyph beside truncated strong title and muted small subtitle. `state` paints a 4 px status dot using `theme::tone(ui, tone)` plus a colored label. Use these primitives in both tables, add the whole-row chevron/hover treatment, and replace Startup's redundant Source/Scope cell with the dynamic secondary value. Services retain PID and shared-host semantics.

- [x] **Step 5: Run focused tests and commit**

Run the Step 2 command and expect PASS. Then:

```bash
git add apps/sweeploom-gui/src/screens/{startup_rows.rs,startup_tests.rs,inventory_view.rs,startup.rs,services.rs,inventory_render_tests.rs}
git commit -m "Refine inventory row presentation"
```

### Task 2: Shared Inspector-style detail shell

**Files:**
- Create: `apps/sweeploom-gui/src/screens/inventory_detail.rs`
- Modify: `apps/sweeploom-gui/src/screens/mod.rs`
- Modify: `apps/sweeploom-gui/src/screens/inventory_view.rs`
- Modify: `apps/sweeploom-gui/src/screens/startup_detail.rs`
- Modify: `apps/sweeploom-gui/src/screens/service_detail.rs`
- Test: `apps/sweeploom-gui/src/screens/inventory_render_tests.rs`

**Interfaces:**
- Produces: `DetailModel { glyph, title, subtitle, status, chips, executable }`.
- Produces: `DetailSection::{Body, Footer}`.
- Produces: `inventory_detail::show(ui, id, open, model, tab, impl FnMut(&mut Ui, DetailTab, DetailSection))`.
- Consumes: existing `inventory_view::DetailTab`, `inspect::{surface, backdrop, hairline, close_button}`, `widgets::{tab_bar, TabSpec}`.

- [x] **Step 1: Strengthen failing detail render tests**

Require the readable title and internal-name subtitle, standard Overview/Resources tabs, footer actions, bounded layout at both viewports, and no raw source ID as the title. Preserve all shared-host and missing-process assertions.

- [x] **Step 2: Run detail tests and confirm failure**

Run:

```bash
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui details_explain_sources_hosts_and_resources_without_fake_metrics -- --exact
```

Expected: FAIL against the current default-window details.

- [x] **Step 3: Implement the shared shell**

Register `mod inventory_detail;`. Build an `egui::Modal` with `Frame::NONE`, the Inspector backdrop and surface. Constrain width/height to the available content rect with a 16 px minimum outer margin. Draw a 64 px header, `TAB_BAR_HEIGHT` tab strip, scrolling body and 56 px footer. Invoke the single content closure with `DetailSection::Body` or `Footer` so only one mutable application borrow is needed.

Use `TabSpec::new(DetailTab::Overview, "Overview")` and `TabSpec::new(DetailTab::Resources, "Resources")` with existing glyphs. Close on the standard button, backdrop and `modal.should_close()`.

- [x] **Step 4: Move Startup and Services content into the shell**

Replace both `egui::Window` calls. Supply the readable name, raw internal identifier as subtitle, status/source/start-type chips and executable to `DetailModel`. Keep existing Overview and Resources content, but style label/value rows and cards like the Inspector. Put Open Process/Open Host Process and reveal actions in the footer.

- [x] **Step 5: Run inventory tests and commit**

Run:

```bash
cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventory -- --test-threads=1
```

Expected: all inventory tests PASS. Commit the five implementation files and render tests with:

```bash
git add apps/sweeploom-gui/src/screens/{inventory_detail.rs,mod.rs,inventory_view.rs,startup_detail.rs,service_detail.rs,inventory_render_tests.rs}
git commit -m "Unify inventory details with SweepLoom Inspector"
```

### Task 3: Visual review and release verification

**Files:**
- Modify only if inspection exposes a defect: the Task 1–2 UI files and their focused tests.
- Update: `docs/superpowers/plans/2026-12-25-startup-services-ui-consistency.md` checkboxes.

- [x] **Step 1: Build the debug tour and capture all target states**

Run the debug build, then capture `startup`, `services`, both detail types and narrow variants in dark/light; capture the wide states in cyber too. Inspect that titles, chips, rows, chevrons, tabs, footer buttons and scrollbars are visible and use the same visual hierarchy as Network and the process Inspector.

- [x] **Step 2: Run final automated verification**

Run sequentially with mingw in `PATH` and `CARGO_BUILD_JOBS=2`:

```bash
cargo +1.97.1-x86_64-pc-windows-gnu fmt --all -- --check
cargo +1.97.1-x86_64-pc-windows-gnu clippy --workspace --all-targets -- -D warnings
cargo +1.97.1-x86_64-pc-windows-gnu test --workspace -- --test-threads=1
cargo +1.97.1-x86_64-pc-windows-gnu build --release -p sweeploom-gui --bin sweeploom-gui
```

Expected: formatting clean, no Clippy warnings, zero failed tests and release exit 0.

- [ ] **Step 3: Publish and launch**

Commit any remaining verified changes without co-authors, push `main`, confirm `HEAD == origin/main`, launch `target/release/sweeploom-gui.exe` through `target/launch-sweeploom.ps1`, and record the actual PID/path/responding state. Leave unrelated untracked files untouched.
