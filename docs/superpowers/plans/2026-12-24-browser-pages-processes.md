# Browser Pages and Processes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace Trees / Processes / Later with real Pages / Processes top tabs, add Tree / Flat inside Processes, and make every action visible, stable and clickable.

**Architecture:** Keep the existing background title reader, process snapshots, browser-session model and Inspector. `BrowserPane` selects Pages or Processes; `ProcessView` selects the existing tree or flat table. A shared row-interaction helper supplies consistent hover/click feedback, while an owned page-row model preserves stable identities during refresh.

**Tech Stack:** Rust 1.97.1, eframe/egui, egui_extras tables, crossbeam channels, existing `sweeploom_tabs`, `sweeploom_core`, headless egui tests.

## Global Constraints

- Exactly two top tabs: **Pages** and **Processes**; Pages is the default.
- **Later** disappears from navigation and running UI state; locally saved Later URL data is not deleted.
- Tree / Flat is a segmented control inside Processes, not another top tab.
- No URL is inferred from a page title and no browser extension or second polling loop is introduced.
- Pages and Processes share `OpenTitles`; switching panes does not clear titles or cancel a read.
- All actionable rows have a pointing-hand cursor, visible hover treatment and an expansion/chevron affordance.
- Only the results surface scrolls; Pages and both process presentations consume the remaining viewport height.
- Real title reads stay on their background thread with a three-second bound and five-second freshness budget.
- No source file is deleted merely to remove Later; its module and UI references are retired instead.
- Work only on `main`, do not touch unrelated `audit/` or the ApplyDjinn plan, and commit without co-authorship.

## File Structure

- `apps/sweeploom-gui/src/screens/browser_state.rs`: pane, process presentation, stable page keys and UI state.
- `apps/sweeploom-gui/src/screens/browser.rs`: two top tabs, shared title-refresh call, Tree / Flat routing.
- `apps/sweeploom-gui/src/screens/browser_pages.rs`: owned window/page rows, full-height virtualized table and page actions.
- `apps/sweeploom-gui/src/screens/browser_tabs.rs`: flat process table only; stable sorting and row actions.
- `apps/sweeploom-gui/src/screens/browser_trees.rs`: existing tree table with stable sorting and shared hover treatment.
- `apps/sweeploom-gui/src/screens/browser_interactions.rs`: one focused helper for pointer, hover outline and chevron painting.
- `apps/sweeploom-gui/src/open_titles.rs`: freshness-aware optional repaint deadline; existing storage and background read remain intact.
- `apps/sweeploom-gui/src/screens/mod.rs`: module/export wiring; remove `browser_later` from compilation.
- `apps/sweeploom-gui/src/rewind/read.rs`: timeline remains available only for Processes → Tree.
- `apps/sweeploom-gui/src/layout_tests_rules.rs`: both Browser panes are trailing-result screens.
- `apps/sweeploom-gui/src/top_tabs_help.rs`: current two-tab help, without Later.
- `apps/sweeploom-gui/src/shots_setup.rs`: Pages, Flat and Tree tour fixtures; no Later fixture.
- `apps/sweeploom-gui/src/screens/browser_tabs_tests.rs`: navigation, grouping, refresh, sorting and interaction tests.
- `apps/sweeploom-gui/src/layout_fixtures.rs` / existing layout tests only if compiler coverage shows a new `ProcessView` exhaustive match is required.

---

### Task 1: Real Pages tab and two-value navigation

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/browser_state.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser_pages.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser_tabs_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/mod.rs`
- Modify: `apps/sweeploom-gui/src/rewind/read.rs`
- Modify: `apps/sweeploom-gui/src/layout_tests_rules.rs`
- Modify: `apps/sweeploom-gui/src/shots_setup.rs`

**Interfaces:**
- Produces: `BrowserPane::{Pages, Processes}`, `ProcessView::{Tree, Flat}`, `PageKey { pid, window, ordinal }`, `browser_pages::draw(&mut SweepLoomApp, &mut egui::Ui)`.
- Consumes: existing `OpenTitles::latest()`, `OpenTab`, process snapshots and `InspectTab::Overview`.

- [ ] **Step 1: Write failing navigation and page-identity tests**

Change the test imports to `use super::super::browser_pages::{PageRow, page_rows, visible_pages};` and `use super::super::browser_state::{BrowserPane, PageKey};`, then add to `browser_tabs_tests.rs`:

```rust
#[test]
fn browser_has_real_pages_and_processes_tabs_only() {
    let app = crate::app::for_tests();
    assert_eq!(app.browser.pane, BrowserPane::Pages);
    let (tabs, selected) = crate::screens::browser_top_tabs(&app);
    let labels: Vec<_> = tabs.iter().map(|tab| tab.label).collect();
    assert_eq!(labels, ["Pages", "Processes"]);
    assert_eq!(selected, crate::top_tabs::TabKey::Browser(BrowserPane::Pages));
    assert!(!tabs.iter().any(|tab| tab.label == "Later" || tab.label == "Trees"));
}

#[test]
fn page_rows_keep_tab_strip_identity_when_flattened() {
    let groups = visible_pages(&titles());
    let rows = page_rows(&groups, &std::collections::HashSet::new());
    assert!(rows.iter().any(|row| matches!(
        row,
        PageRow::Page { key: PageKey { pid: 10, window: 0, ordinal: 0 }, .. }
    )));
}
```

- [ ] **Step 2: Run the tests and capture RED**

Run:

```bash
export PATH="$USERPROFILE/scoop/apps/mingw/current/bin:$PATH" && "/c/Users/SergiiZiborov/.cargo/bin/cargo.exe" +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui browser_ -- --test-threads=4
```

Expected: compilation fails because `BrowserPane::Pages`, `PageRow` and `PageKey` do not exist. Do not treat an unbuilt test as a pass.

- [ ] **Step 3: Replace Browser state and top-tab routing**

Use these complete state types in `browser_state.rs` and keep the existing sort/tree/process fields:

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BrowserPane {
    #[default]
    Pages,
    Processes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProcessView {
    Tree,
    #[default]
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub pid: u32,
    pub window: usize,
    pub ordinal: usize,
}
```

`BrowserUi` contains `process_view: ProcessView`, `collapsed_pages: HashSet<(u32, usize)>`, `selected_page: Option<PageKey>`, and no `later_urls` or `later_count`. Initialize `pane`, `process_view`, `collapsed_pages` and `selected_page` with their defaults.

In `browser.rs`, produce exactly:

```rust
let mut pages = tab(BrowserPane::Pages, TabGlyph::TabPair, "Pages", "Visible browser pages");
let mut processes = tab(BrowserPane::Processes, TabGlyph::Tree, "Processes", "Browser processes");
```

Attach the page count from `app.browser.titles.latest().map(|titles| titles.tabs.len())` and the process count from the current browser-related process iterator. `pick_tab` only assigns `app.browser.pane = pane`; it never calls `titles.clear()`.

`ui_browser` builds the same title request for both panes on Windows, calls the shared reader and routes:

```rust
match app.browser.pane {
    BrowserPane::Pages => browser_pages::draw(app, ui),
    BrowserPane::Processes => {
        crate::widgets::segmented(ui, &mut app.browser.process_view, &[
            (ProcessView::Tree, "Tree"),
            (ProcessView::Flat, "Flat"),
        ]);
        match app.browser.process_view {
            ProcessView::Tree => browser_trees::draw(app, ui),
            ProcessView::Flat => browser_tabs::draw(app, ui),
        }
    }
}
```

Remove `mod browser_later;` from `screens/mod.rs`. Update `rewind/read.rs` to `Nav::Browser => app.browser.pane == BrowserPane::Processes && app.browser.process_view == ProcessView::Tree`. Make `layout_tests_rules.rs` return `true` for `Nav::Browser` and remove its unused `BrowserPane` import. Update shot fixtures to Pages, Processes → Flat and Processes → Tree; remove the Later shot without deleting `browser_later.rs`.

- [ ] **Step 4: Implement the owned, full-height Pages model and table**

In `browser_pages.rs`, retain `title_request` and `visible_pages`, sort groups by `(pid, window)`, and add:

```rust
#[derive(Clone, Debug)]
pub(super) enum PageRow {
    Window { pid: u32, window: usize, title: String, count: usize },
    Page { key: PageKey, title: String, active: bool },
}

pub(super) fn page_rows(
    groups: &[WindowPages],
    collapsed: &std::collections::HashSet<(u32, usize)>,
) -> Vec<PageRow> {
    let mut out = Vec::new();
    for group in groups {
        out.push(PageRow::Window {
            pid: group.pid,
            window: group.window,
            title: group.window_title.clone(),
            count: group.pages.len(),
        });
        if collapsed.contains(&(group.pid, group.window)) {
            continue;
        }
        for (ordinal, page) in group.pages.iter().enumerate() {
            out.push(PageRow::Page {
                key: PageKey { pid: group.pid, window: group.window, ordinal },
                title: page.title.clone(),
                active: page.active,
            });
        }
    }
    out
}
```

`draw` clones the latest groups/rows before taking mutable UI state, renders one `egui_extras::TableBuilder` with a remainder column and `.body(|body| body.rows(36.0, rows.len(), ...))`, and places it in `widgets::fit::trailing(ui, 0.0, ...)` with `min_scrolled_height` and `max_scroll_height` set to the supplied height.

Window rows toggle `(pid, window)` in `collapsed_pages`. Page rows set `selected_page`, find the current `ProcessKey` by `page_key.pid`, and open `inspect::Subject::Process(key)` at `InspectTab::Overview`. A missing process key leaves a truthful hover message and performs no navigation. Window rows show `▸/▾` and page rows show `●/○`; long titles use truncated labels with full-title hover text.

- [ ] **Step 5: Run focused tests and commit the independently working navigation**

Run:

```bash
export PATH="$USERPROFILE/scoop/apps/mingw/current/bin:$PATH" && "/c/Users/SergiiZiborov/.cargo/bin/cargo.exe" +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui screens::browser -- --test-threads=4
```

Expected: all Browser tests pass. Then run `cargo fmt --all` and commit only the Task 1 files:

```bash
git add apps/sweeploom-gui/src/screens/browser_state.rs apps/sweeploom-gui/src/screens/browser.rs apps/sweeploom-gui/src/screens/browser_pages.rs apps/sweeploom-gui/src/screens/browser_tabs_tests.rs apps/sweeploom-gui/src/screens/mod.rs apps/sweeploom-gui/src/rewind/read.rs apps/sweeploom-gui/src/layout_tests_rules.rs apps/sweeploom-gui/src/shots_setup.rs && git commit -m "Add a real Browser pages tab"
```

---

### Task 2: Shared click feedback and stable Tree / Flat tables

**Files:**
- Create: `apps/sweeploom-gui/src/screens/browser_interactions.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser_tabs.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser_trees.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser_pages.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser_tabs_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/mod.rs`

**Interfaces:**
- Produces: `browser_interactions::finish_row(egui::Response) -> egui::Response`.
- Consumes: Task 1's `ProcessView`, page actions and existing process/tree `TableRow` responses.

- [ ] **Step 1: Add failing stability and title-preservation tests**

```rust
#[test]
fn switching_browser_panes_keeps_cached_titles() {
    let mut app = crate::app::for_tests();
    app.browser.titles.pin(titles());
    crate::screens::browser_pick_tab(&mut app, BrowserPane::Processes);
    crate::screens::browser_pick_tab(&mut app, BrowserPane::Pages);
    assert_eq!(app.browser.titles.latest(), Some(&titles()));
}

#[test]
fn equal_process_metrics_use_pid_as_a_stable_tiebreaker() {
    let mut rows = vec![task_row_for_test(20), task_row_for_test(10)];
    sort_rows(&mut rows, Sort::size_desc());
    assert_eq!(rows.iter().map(|row| row.pid).collect::<Vec<_>>(), [10, 20]);
}
```

Add this complete constructor inside the test module; both rows have equal RSS, CPU, family and role:

```rust
fn task_row_for_test(pid: u32) -> TaskRow {
    TaskRow {
        key: ProcessKey::new(pid, None),
        family: "Edge",
        role: "Renderer".into(),
        page: "—".into(),
        linked: false,
        pid,
        rss: 100,
        cpu: 0.0,
        remote: "—".into(),
    }
}
```

- [ ] **Step 2: Run RED**

Run the two test names with the same Cargo test command. Expected: `titles()` comparison and `task_row_for_test` support are missing, or PID order is `[20, 10]`.

- [ ] **Step 3: Add the shared interaction helper**

Register `mod browser_interactions;` and implement:

```rust
use eframe::egui::{self, Align2, FontId, Stroke, StrokeKind, vec2};

pub(super) fn finish_row(response: egui::Response) -> egui::Response {
    let response = crate::widgets::pointer(response);
    if response.hovered() {
        let painter = response.ctx.layer_painter(response.layer_id).with_clip_rect(response.rect);
        let rect = response.rect.shrink2(vec2(2.0, 1.0));
        painter.rect_stroke(rect, 5.0, Stroke::new(1.0, crate::theme::accent()), StrokeKind::Inside);
        painter.text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            Align2::CENTER_CENTER,
            "›",
            FontId::proportional(18.0),
            crate::theme::accent(),
        );
    }
    response
}
```

Call `finish_row(row.response())` instead of `pointer(row.response())` in Pages, Flat and Tree. Do not open the Inspector when an address link or checkbox already consumed the click. Keep `row.set_selected` tied only to actual selection, not hover.

- [ ] **Step 4: Remove the embedded page block and stabilize process sorting**

Delete `draw_pages`, the `OpenTitles` call and `title_request` import from `browser_tabs.rs`; Task 1's `browser.rs` owns title reading. Flat now starts with its concise process-data caption and the table consumes all remaining height.

Add PID tiebreakers to both sort implementations:

```rust
let order = match sort.col {
    Col::Name => left.role.cmp(&right.role),
    Col::Cpu => left.cpu.total_cmp(&right.cpu),
    Col::Status => left.family.cmp(right.family),
    _ => left.rss.cmp(&right.rss),
};
let order = order.then(left.pid.cmp(&right.pid));
if sort.desc { order.reverse() } else { order }
```

For tree rows, apply `.then(left.pid.cmp(&right.pid))` to the existing matched ordering before the same reverse/forward choice.

- [ ] **Step 5: Run Browser tests and commit**

Run all `screens::browser` tests plus `open_titles::tests`, then format. Expected: all pass. Commit:

```bash
git add apps/sweeploom-gui/src/screens/browser_interactions.rs apps/sweeploom-gui/src/screens/browser_tabs.rs apps/sweeploom-gui/src/screens/browser_trees.rs apps/sweeploom-gui/src/screens/browser_pages.rs apps/sweeploom-gui/src/screens/browser_tabs_tests.rs apps/sweeploom-gui/src/screens/mod.rs && git commit -m "Make Browser rows responsive and stable"
```

---

### Task 3: Freshness deadline, help and complete tour/layout coverage

**Files:**
- Modify: `apps/sweeploom-gui/src/open_titles.rs`
- Modify: `apps/sweeploom-gui/src/screens/browser.rs`
- Modify: `apps/sweeploom-gui/src/top_tabs_help.rs`
- Modify: `apps/sweeploom-gui/src/shots_setup.rs`
- Modify: `apps/sweeploom-gui/src/layout_tests_rules.rs`
- Test: `apps/sweeploom-gui/src/open_titles.rs` inline tests and existing layout tests

**Interfaces:**
- Changes: `OpenTitles::want(&mut self, &egui::Context, Request) -> Option<Duration>`; existing callers may ignore the return value.
- Returns: `Some(remaining)` only when a fresh cached result needs a future refresh; `None` while pinned or pending, with the worker requesting repaint on completion.

- [ ] **Step 1: Write the failing freshness test**

Inside `open_titles.rs` tests:

```rust
#[test]
fn a_fresh_store_returns_only_its_remaining_refresh_delay() {
    let mut titles = OpenTitles {
        latest: Some(Stored {
            request: Request::default(),
            titles: Titles::default(),
            at: Instant::now(),
        }),
        ..OpenTitles::default()
    };
    let delay = titles.want(&egui::Context::default(), Request::default());
    assert!(delay.is_some_and(|delay| delay > Duration::ZERO && delay <= REFRESH));
    assert!(titles.pending.is_none());
}
```

- [ ] **Step 2: Run RED and implement the minimal return-value change**

Run `cargo test -p sweeploom-gui open_titles::tests::a_fresh_store_returns_only_its_remaining_refresh_delay`. Expected: `want` currently returns `()`.

Change the fresh branch to `return Some(REFRESH.saturating_sub(stored.at.elapsed()))`; every other early return is `None`, and the end of `want` is `None`. In Browser, request a repaint only for `Some(delay)`. The background thread continues to call `ctx.request_repaint()` when a result arrives.

- [ ] **Step 3: Update user-facing and tour coverage**

Set Browser help to:

```text
Pages groups visible page titles by browser window; click a page to inspect its owning browser process. Processes switches between Tree and Flat task-manager views with memory, CPU, sockets and clickable addresses when the OS exposes them.
```

Ensure tour fixtures are exactly `browser-pages`, `browser-pages-880`, `browser-flat`, `browser-flat-880`, `browser-tree`, and their setup pins title data for Pages and Flat. No `browser-later` fixture remains. Both Browser panes must report a trailing scrolling surface in layout rules.

- [ ] **Step 4: Run focused verification and commit**

Run `open_titles::tests`, all Browser tests, top-tab tests and layout tests. Expected: all pass and no exhaustive `BrowserPane` matches remain. Run formatting and commit:

```bash
git add apps/sweeploom-gui/src/open_titles.rs apps/sweeploom-gui/src/screens/browser.rs apps/sweeploom-gui/src/top_tabs_help.rs apps/sweeploom-gui/src/shots_setup.rs apps/sweeploom-gui/src/layout_tests_rules.rs && git commit -m "Stabilize Browser title refresh and tours"
```

---

### Task 4: Full verification, release restart and publication

**Files:**
- Verify only; no intentional source changes unless a failing test identifies a concrete regression.

**Interfaces:**
- Consumes: all previous tasks and `target/launch-sweeploom.ps1`.
- Produces: tested `target/release/sweeploom-gui.exe`, published `main`, live Pages and Processes inspection evidence.

- [ ] **Step 1: Run the complete quality gate sequentially**

```bash
export PATH="$USERPROFILE/scoop/apps/mingw/current/bin:$PATH" && "/c/Users/SergiiZiborov/.cargo/bin/cargo.exe" +1.97.1-x86_64-pc-windows-gnu fmt --all -- --check && "/c/Users/SergiiZiborov/.cargo/bin/cargo.exe" +1.97.1-x86_64-pc-windows-gnu clippy --workspace --all-targets -- -D warnings && "/c/Users/SergiiZiborov/.cargo/bin/cargo.exe" +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui -- --test-threads=4 && git diff --check
```

Expected: zero Clippy warnings, zero failed tests, no whitespace errors. Do not run another Cargo command concurrently.

- [ ] **Step 2: Review the exact diff and commit any remaining intentional changes**

Run `git status --short`, `git diff --check`, `git diff --stat`, and inspect all changed files. Exclude `audit/` and `docs/superpowers/plans/2026-12-22-applydjinn-focused-marketplace.md`. Commit remaining Browser source/test changes with `git commit -m "Finish Browser pages and processes"` only if Task 1–3 left any intentional changes; otherwise proceed without an empty commit.

- [ ] **Step 3: Build the release executable**

```bash
export PATH="$USERPROFILE/scoop/apps/mingw/current/bin:$PATH" && "/c/Users/SergiiZiborov/.cargo/bin/cargo.exe" +1.97.1-x86_64-pc-windows-gnu build --release -p sweeploom-gui --bin sweeploom-gui
```

Expected: `Finished release profile` and a newly written `target/release/sweeploom-gui.exe`.

- [ ] **Step 4: Close old project executables, launch and inspect live**

Run `powershell.exe -NoProfile -ExecutionPolicy Bypass -File "target/launch-sweeploom.ps1"`; it stops only SweepLoom executables under this project root. Confirm `Responding = True`, a nonzero `MainWindowHandle`, title `SweepLoom`, and the exact release path.

Inspect the actual window and capture it with `target/capture-sweeploom.ps1`. Verify: top tabs are exactly Pages and Processes; Pages has no process table beneath it; Processes has Tree / Flat; Later is absent; page/window rows and process rows show hover feedback; clicks toggle or open the correct Inspector; address links and checkboxes do not double-trigger; scrolling and five-second refreshes preserve visible state; AI remains absent from the sidebar.

- [ ] **Step 5: Publish and report evidence**

Run `git push origin main`, then verify `git rev-parse HEAD` equals `git rev-parse origin/main` and `git show -s --format=%B HEAD` contains no co-authorship trailer. Report the commit, test totals, running PID/path and live UI result. Do not claim completion if any of these checks failed.
