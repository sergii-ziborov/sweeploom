# OSV Results Explorer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn Watch → Packages into a cached, searchable OSV results explorer with folder/package/severity grouping, analytics, virtualized nested rows, and advisory detail dialogs.

**Architecture:** Extend the existing OSV report without sending local paths. The OSV crate owns collection, `scale::query`, and conversion; the GUI owns cache location and in-memory view state. Pure explorer models produce deduplicated summaries and stable rows, while small egui modules render charts, virtualized rows, and one bounded `egui::Modal`.

**Tech Stack:** Rust 2024, serde/serde_json, eframe/egui 0.33, existing `OsvCache`, `scale::query`, `egui::ScrollArea::show_rows`.

## Global Constraints

- A project is any folder containing resolved dependencies; preserve recursive discovery and the existing scan flow.
- Only package ecosystem/name/version and advisory data enter the cache or network requests; never folder paths.
- Deduplicate global findings by `(ecosystem, package, version, advisory id)`; keep folder occurrences visible.
- Keep `Unknown` separate from `Low`, and unmaintained notices separate from vulnerabilities.
- Filtering, grouping, expansion, and details never rescan or use the network.
- Only the results surface scrolls; summary, chart, toolbar, and headings stay fixed.
- Files stay within 300 lines and Rust functions within 100 lines; commits contain no co-authorship.

---

### Task 1: Advisory details and cache version 2

**Files:**
- Modify: `crates/sweeploom-osv/src/advisory.rs`
- Modify: `crates/sweeploom-osv/src/advisory_tests.rs`
- Modify: `crates/sweeploom-osv/src/cache.rs`
- Modify: `crates/sweeploom-osv/src/cache_tests.rs`
- Modify: `crates/sweeploom-osv/src/model.rs`
- Modify: `crates/sweeploom-osv/src/ask.rs`

**Interfaces:**
- Produces: `Advisory { description: String, references: Vec<String>, .. }` and the same two public fields on `Hit`.
- Preserves: `Advisory::fixed_in`, existing range/alias/TTL limits, and atomic `OsvCache::save`.

- [ ] **Step 1: Add failing parser and cache tests**

```rust
let detail = parse(r#"{"id":"GHSA-1","details":"First line\nSecond line",
 "references":[{"url":"https://example.com/advisory"},{"url":"file:///etc/passwd"},
 {"url":"javascript:alert(1)"}]}"#).unwrap();
assert_eq!(detail.description, "First line\nSecond line");
assert_eq!(detail.references, ["https://example.com/advisory"]);
```

Add a round-trip assertion for both fields, a serialized version-1 cache test expecting an empty cache, and a description longer than 20,000 characters expecting exactly 20,000.

- [ ] **Step 2: Run focused tests and confirm RED**

Run: `cargo test --locked -p sweeploom-osv advisory; cargo test --locked -p sweeploom-osv cache`
Expected: compilation or assertions fail because the fields and version-2 behavior do not exist.

- [ ] **Step 3: Implement bounded parsing and propagation**

Add `MAX_DESCRIPTION = 20_000`, `MAX_REFERENCES = 32`, and `MAX_REFERENCE = 2_048`. Preserve newlines in descriptions, reject control characters other than `\n` and `\t`, and accept only nonempty `http://` or `https://` URLs without whitespace/control characters. Add `#[serde(default)]` to new fields, populate them in `ask::hits`, and change cache `VERSION` to `2`.

```rust
fn reference(value: &Value) -> Option<String> {
    let url = value.get("url")?.as_str()?.trim();
    let valid = (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() <= MAX_REFERENCE
        && !url.chars().any(|c| c.is_control() || c.is_whitespace());
    valid.then(|| url.to_owned())
}
```

- [ ] **Step 4: Verify GREEN**

Run: `cargo test --locked -p sweeploom-osv`
Expected: all OSV tests pass, including version-1 invalidation and no-path cache coverage.

### Task 2: Cached recursive GUI project checks

**Files:**
- Create: `crates/sweeploom-osv/src/cached.rs`
- Create: `crates/sweeploom-osv/src/cached_tests.rs`
- Modify: `crates/sweeploom-osv/src/lib.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_job.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_job_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories.rs`

**Interfaces:**
- Produces: `pub fn check_projects_cached(roots: &[PathBuf], cache: &mut OsvCache) -> Result<Report, String>`.
- Produces: GUI `cache_path(locations: &UserLocations) -> PathBuf` selecting `<cache>/sweeploom/osv.json`, falling back to `<app_data>/osv.json`.
- Consumes: existing `project_many::collect`, `scale::query`, `QueryOutcome`, and recursive `project_roots`.

- [ ] **Step 1: Write failing conversion and cache-path tests**

Construct two packages sharing an advisory and a `QueryOutcome` with one hydrated and one missing advisory. Assert checked count, `used_in`, fixed versions, `detailed`, notes, and unchecked partial status. Add a fake locations test for both cache branches and a save failure test expecting a report note rather than an error.

```rust
assert_eq!(report.hits[0].used_in, vec![PathBuf::from("/work/a")]);
assert!(!report.hits[1].detailed);
assert!(report.partial);
assert!(report.notes.iter().any(|note| note.contains("cache")));
```

- [ ] **Step 2: Run tests and confirm RED**

Run: `cargo test --locked -p sweeploom-osv cached && cargo test --locked -p sweeploom-gui advisories_job`
Expected: missing cached module/path helper and failing save-note behavior.

- [ ] **Step 3: Implement collection, query conversion, and background persistence**

Map each distinct package through `PkgKey`, call `scale::query` with default budgets, and convert each returned id into a `Hit` with advisory fields and `used_in`. Include stale/unchecked/unhydrated notes. In the GUI job, load before checking and save afterward; append `Could not save the OSV cache: {error}` on failure. Pass `UserLocations` into the background job instead of only `home`.

```rust
let outcome = scale::query(&keys, cache, &Budget::default(), &AtomicBool::new(false));
let mut report = report_from_outcome(collected, outcome);
report.hits.sort_by(|a, b| finding_key(a).cmp(&finding_key(b)));
```

- [ ] **Step 4: Verify GREEN and recursive discovery**

Run: `cargo test --locked -p sweeploom-osv cached && cargo test --locked -p sweeploom-gui advisories_job`
Expected: all focused tests pass, including nested-folder discovery and save-failure notes.

### Task 3: Pure explorer model and stable nested rows

**Files:**
- Create: `apps/sweeploom-gui/src/screens/advisories_explorer.rs`
- Create: `apps/sweeploom-gui/src/screens/advisories_explorer_tests.rs`
- Create: `apps/sweeploom-gui/src/screens/advisories_rows.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories.rs`

**Interfaces:**
- Produces: `Grouping::{Folders, Packages, Severity}`, `ExplorerState { grouping, search, severity, collapsed, selected }`.
- Produces: `Summary { vulnerabilities, unmaintained, folders, severities, ecosystems }`.
- Produces: `rows(hits, base, grouping, search, severity, collapsed) -> Vec<Row>`; every group key is derived from stable content, never a row index.

- [ ] **Step 1: Add failing model tests**

Cover duplicate hits in two folders, separate unmaintained totals, unknown severity, root/relative folder labels, all three groupings, search across every required field, severity filtering, and clearing filters.

```rust
assert_eq!(summary.vulnerabilities, 1);
assert_eq!(summary.unmaintained, 1);
assert_eq!(summary.severities[&Severity::Unknown], 1);
assert_eq!(folder_label(Path::new("/work"), Path::new("/work")), "work");
assert_eq!(folder_label(Path::new("/work/a"), Path::new("/work")), "a");
```

Add two differently ordered hit lists and assert identical group keys after expansion/collapse.

- [ ] **Step 2: Run model tests and confirm RED**

Run: `cargo test --locked -p sweeploom-gui advisories_explorer`
Expected: missing model/types and failing grouping assertions.

- [ ] **Step 3: Implement filtering, deduplication, and rows**

Use `HashSet<(String, String, String, String)>` for global identity and folder-local identity. Match case-insensitively against path, package, version, id, aliases, and summary. Build folder→package/version→advisory, package/version→advisory, and severity→package/version→advisory rows. Omit descendants of collapsed stable keys.

- [ ] **Step 4: Verify GREEN**

Run: `cargo test --locked -p sweeploom-gui advisories_explorer`
Expected: all grouping/filter/count/identity tests pass without network access.

### Task 4: Analytics, toolbar, and virtualized results surface

**Files:**
- Create: `apps/sweeploom-gui/src/screens/advisories_chart.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_report.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories.rs`
- Modify: `apps/sweeploom-gui/src/layout_tests.rs`

**Interfaces:**
- Consumes: `Summary`, `ExplorerState`, and `Row` from Task 3.
- Produces: one fixed summary strip, severity stacked bar, horizontal ecosystem bars, toolbar, and `show_rows` results viewport.

- [ ] **Step 1: Add failing chart/layout tests**

Use 2,000 findings and assert that row virtualization receives 2,000 logical rows while only visible callbacks are rendered. At 880×600 and 1802×1107 assert no page overflow, trailing list fit, visible scrollbar policy, and stationary summary/toolbar. Add an empty-filter test with a clear action.

- [ ] **Step 2: Run layout tests and confirm RED**

Run: `cargo test --locked -p sweeploom-gui advisories_report`
Expected: current tall cards/notes/table fail the new compact layout and virtualization assertions.

- [ ] **Step 3: Implement the screen**

Replace stat cards and the notes block with compact counters and `egui::CollapsingHeader` diagnostics. Draw severity segments and ecosystem bars with `ui.painter()` using existing theme tones. Keep the existing selector and scan action. Use fixed-height rows and `ScrollArea::vertical().scroll_bar_visibility(AlwaysVisible).show_rows(...)`, with indentation from `Row.depth`; group clicks toggle stable keys and advisory clicks clone the hit into `selected`.

```rust
let height = ui.available_height().max(80.0);
egui::ScrollArea::vertical()
    .id_salt("osv-explorer-rows")
    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
    .max_height(height)
    .show_rows(ui, ROW_H, rows.len(), |ui, range| {
        for index in range { draw_row(ui, &rows[index], state); }
    });
```

- [ ] **Step 4: Verify GREEN**

Run: `cargo test --locked -p sweeploom-gui advisories_`
Expected: chart, empty state, large-list, and short-window tests pass.

### Task 5: Bounded advisory detail modal

**Files:**
- Create: `apps/sweeploom-gui/src/screens/advisories_detail.rs`
- Create: `apps/sweeploom-gui/src/screens/advisories_detail_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories_report.rs`
- Modify: `apps/sweeploom-gui/src/screens/advisories.rs`

**Interfaces:**
- Consumes: `ExplorerState.selected: Option<Hit>`.
- Produces: `show(ctx, selected: &mut Option<Hit>)` using the existing `egui::Modal` and inspector surface/backdrop.

- [ ] **Step 1: Add failing presentation tests**

Test detailed versus undetailed copy, no-fix distinction, CVSS derived score, all folders, aliases/dates, and validated links. At 400×300 and 880×600 assert modal bounds and internal scrolling.

```rust
assert_eq!(fix_label(&undetailed), "Details unavailable");
assert_eq!(fix_label(&detailed_without_fix), "No fix listed");
assert!(detail_text(&hit).contains("repoA"));
```

- [ ] **Step 2: Run detail tests and confirm RED**

Run: `cargo test --locked -p sweeploom-gui advisories_detail`
Expected: missing dialog and presentation helpers.

- [ ] **Step 3: Implement the dialog**

Show id, summary, description, kind, severity, CVSS vector/score, package context, fixed releases, every folder, aliases, dates, OSV link, and validated references. Cap size to the window minus 16 points, place long content in a bounded vertical `ScrollArea`, and provide Close plus Escape handling. Clear `selected` only on explicit close.

- [ ] **Step 4: Verify GREEN**

Run: `cargo test --locked -p sweeploom-gui advisories_detail`
Expected: all content and bounded-layout tests pass.

### Task 6: Full verification and delivery

**Files:**
- Verify all files changed in Tasks 1–5; do not include `audit/` or diagnostic files under `target/`.

- [ ] **Step 1: Run static and automated checks**

```bash
cargo fmt --all -- --check
cargo test --workspace --locked
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/check-lines.ps1
git diff --check
```

Expected: zero failures; environment-specific build-dir overrides must not leak into tests.

- [ ] **Step 2: Build and inspect the actual application**

Run: `cargo build --release --locked -p sweeploom-gui` and start `target/release/sweeploom-gui.exe`. Scan a folder containing nested projects; switch all groupings, search/filter/clear, expand/collapse, scroll a large result, open and scroll details, and resize to a short window. Confirm Watch remains responsive and no scan occurs during local view operations.

- [ ] **Step 3: Commit without co-authorship**

Stage only the Packages implementation; keep the verified hang fix in its own earlier commit. Commit Packages as `Add OSV results explorer`, inspect `git show --format=fuller --stat`, and leave publication until the owner inspects the new Packages screen.
