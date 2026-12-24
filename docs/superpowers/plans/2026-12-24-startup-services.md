# Startup and Services Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add WORKSPACE Startup and Services screens with real local inventories, detailed metadata and honestly attributed live process resources.

**Architecture:** A new `sweeploom-inventory` crate owns cross-platform startup parsing and Windows SCM reads. The GUI caches reports on bounded background workers and joins them to existing process snapshots; the existing network service-host cache consumes the same SCM implementation.

**Tech Stack:** Rust 1.97.1, windows-sys 0.61, windows-registry 0.6, quick-xml 0.41, egui/egui_extras, crossbeam-channel.

## Global Constraints

- Startup and Services are separate WORKSPACE items immediately after Browser.
- Read-only diagnostics: no start/stop/disable/delete actions.
- All OS inventory reads run off the UI thread; no always-on hidden poller.
- Shared-host resources are labelled host totals and never double counted.
- Redact displayed commands; persist no commands, sockets or inventory reports.
- Empty, unsupported, partial-failure and unreadable states remain distinct.

---

### Task 1: Inventory crate and full Windows service records

**Files:**
- Create: `crates/sweeploom-inventory/Cargo.toml`
- Create: `crates/sweeploom-inventory/src/lib.rs`
- Create: `crates/sweeploom-inventory/src/services.rs`
- Create: `crates/sweeploom-inventory/src/services_win.rs`
- Create: `crates/sweeploom-inventory/src/service_descriptions.rs`
- Modify: `Cargo.toml`
- Modify: `crates/sweeploom-network/Cargo.toml`
- Modify: `crates/sweeploom-network/src/services_win.rs`

**Interfaces:**
- Produces:
  - `ServiceRecord { name, display_name, status, start_type, pid, command, account, dependencies, description }`.
  - `ServiceReport { services: Vec<ServiceRecord>, issues: Vec<String>, captured_at: SystemTime }`.
  - `pub fn service_inventory() -> ServiceReport`.
  - `pub fn service_explanation(name: &str) -> Option<&'static str>`.
- Consumes: Win32 `EnumServicesStatusExW`, `OpenServiceW`, `QueryServiceConfigW`, `QueryServiceConfig2W`.

- [ ] **Step 1: Add model tests before FFI implementation**

Test default unknown metadata, status/start-type labels, multi-SZ dependency decoding and curated descriptions:

```rust
assert_eq!(decode_multi_sz(&[66, 73, 84, 83, 0, 0]), vec!["BITS"]);
assert!(service_explanation("Dnscache").unwrap().contains("DNS"));
assert!(service_explanation("DefinitelyUnknownService").is_none());
```

Add a Windows-only smoke test asserting that the report contains both a familiar running service and stopped services when the machine has them; do not require a particular service to be running.

- [ ] **Step 2: Run tests and verify missing-crate failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-inventory`
Expected: package does not exist before scaffolding.

- [ ] **Step 3: Create the crate and implement bounded SCM enumeration**

Register the crate in the workspace. Use `SERVICE_STATE_ALL`, not only `SERVICE_ACTIVE`. Open each service with `SERVICE_QUERY_CONFIG`; if that fails, retain the enum row and add one source issue. Two-call buffers use `u64` storage for alignment and close every handle. `QueryServiceConfig2W(SERVICE_CONFIG_DESCRIPTION)` supplies the Windows description.

The public model uses owned data and these enums:

```rust
pub enum ServiceStatus { Running, Stopped, Paused, StartPending, StopPending, Other(u32) }
pub enum StartType { Automatic, Manual, Disabled, Boot, System, Other(u32) }
```

`service_explanation` is an offline `eq_ignore_ascii_case` match for common services including `Dnscache`, `BITS`, `WSearch`, `SysMain`, `Schedule`, `Spooler`, `WinDefend`, `wuauserv`, `EventLog`, `LanmanServer`, `LanmanWorkstation` and `W32Time`.

Replace `sweeploom-network/src/services_win.rs::load` with a mapping from `service_inventory()` so hosted-service labels and the new screen cannot diverge.

- [ ] **Step 4: Run inventory and network service tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-inventory`
Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-network services`
Expected: all pass; existing `hosted_services` behavior remains unchanged.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/sweeploom-inventory crates/sweeploom-network
git commit -m "Inventory Windows services and descriptions"
```

### Task 2: Startup registry, folders and scheduled tasks

**Files:**
- Create: `crates/sweeploom-inventory/src/startup.rs`
- Create: `crates/sweeploom-inventory/src/startup_files.rs`
- Create: `crates/sweeploom-inventory/src/startup_registry.rs`
- Create: `crates/sweeploom-inventory/src/startup_tasks.rs`
- Test: `crates/sweeploom-inventory/src/startup_tests.rs`

**Interfaces:**
- Produces:
  - `StartupEntry { id, name, source, scope, enabled, command, path, description }`.
  - `StartupReport { entries: Vec<StartupEntry>, issues: Vec<String>, captured_at: SystemTime }`.
  - `pub fn startup_inventory() -> StartupReport`.
  - `pub fn parse_scheduled_tasks(xml: &str) -> Result<Vec<StartupEntry>, String>` for pure tests.
- Consumes: windows-registry, bounded file reads, `schtasks.exe /Query /XML ONE`, quick-xml.

- [ ] **Step 1: Write parser and identity tests**

Cover HKCU/HKLM Run and RunOnce, quoted commands, `.cmd` first executable command, shortcut unresolved state, duplicate source identities and this XML shape:

```xml
<Tasks><Task><RegistrationInfo><URI>\Example</URI></RegistrationInfo>
<Settings><Enabled>true</Enabled></Settings>
<Triggers><LogonTrigger /></Triggers>
<Actions><Exec><Command>C:\Apps\example.exe</Command><Arguments>--background</Arguments></Exec></Actions>
</Task></Tasks>
```

Assert one `ScheduledTask` entry, user scope where the XML principal is a user, `enabled`, the exact command and stable ID `task:\Example`. A `TimeTrigger` alone produces no entry; a `BootTrigger` produces a system-scope entry.

- [ ] **Step 2: Verify tests fail**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-inventory startup`
Expected: startup module/functions are missing.

- [ ] **Step 3: Implement source readers**

Enumerate HKCU/HKLM `Software\Microsoft\Windows\CurrentVersion\Run` and `RunOnce` with a 256-value cap. Read user Startup and `%PROGRAMDATA%\Microsoft\Windows\Start Menu\Programs\StartUp` with a 256-file cap and 64 KiB shortcut/script read cap. Reuse the existing command and shortcut extraction logic, retaining unresolved entries instead of dropping them.

Run `schtasks` with `CREATE_NO_WINDOW`, a bounded output and XML parsing through quick-xml. XML `<Tasks>` contains repeated `<Task>` elements and comments. Include only `LogonTrigger` or `BootTrigger`. Capture `RegistrationInfo.URI`, `Description`, `Settings.Enabled`, `Principals` and every `Actions.Exec`. No localized CSV parsing.

Non-Windows folders use the current LaunchAgents, `.config/autostart` and `.config/systemd/user` behavior. Missing normal folders are empty; actual read failures become issues.

- [ ] **Step 4: Run pure and live tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-inventory startup`
Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-inventory -- --ignored`
Expected: parser tests pass; the live Windows smoke test returns at least one real startup source or a truthful empty report with no panic.

- [ ] **Step 5: Commit**

```bash
git add crates/sweeploom-inventory Cargo.lock
git commit -m "Read startup entries and scheduled tasks"
```

### Task 3: Background report caches and WORKSPACE navigation

**Files:**
- Create: `apps/sweeploom-gui/src/inventory.rs`
- Create: `apps/sweeploom-gui/src/inventory_tests.rs`
- Modify: `apps/sweeploom-gui/src/main.rs`
- Modify: `apps/sweeploom-gui/src/app.rs`
- Modify: `apps/sweeploom-gui/src/app_build.rs`
- Modify: `apps/sweeploom-gui/src/app_live.rs`
- Modify: `apps/sweeploom-gui/src/nav.rs`
- Modify: `apps/sweeploom-gui/src/chrome.rs`
- Modify: `apps/sweeploom-gui/src/top_tabs_help.rs`
- Modify: `apps/sweeploom-gui/Cargo.toml`

**Interfaces:**
- Produces:
  - `InventoryCache<T>::want(&mut self, &egui::Context, Duration, fn() -> T)`.
  - `InventoryCache<T>::latest()`, `refresh()`, `take_finished()`.
  - `Nav::Startup`, `Nav::Services`, `screens::ui_startup`, `screens::ui_services`.
- Consumes: Task 1/2 report loaders and the existing background repaint pattern.

- [ ] **Step 1: Write cache and navigation tests**

Test that a fresh cache starts one worker, a second `want` does not start another, a completed result replaces `latest`, `refresh` preserves `latest`, and a disconnected worker clears `pending`. Assert `Nav::ALL` order `Browser, Startup, Services, Vault`, both require live samples and Store visibility follows the platform capability.

- [ ] **Step 2: Verify failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventory_cache`
Expected: cache and new variants are missing.

- [ ] **Step 3: Implement bounded cache and routing**

`InventoryCache<T>` stores `Option<Stored<T>>`, `Option<Receiver<T>>` and a manual dirty flag. Each worker has a bounded channel and a unique thread name. `want` applies completed results before checking freshness and returns the remaining repaint delay. `refresh` changes only the freshness flag; it never clears rows.

Add `StartupUi` and `ServicesUi` to app state. Their caches call `startup_inventory` and `service_inventory` with 30 s and 10 s freshness respectively, only from visible screen UI. Manual refresh sets the dirty flag. Route both screens and add concise help; do not add Browser top tabs.

- [ ] **Step 4: Run navigation and app live-state tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui nav::tests`
Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui inventory`
Expected: all pass without real inventory I/O in fixtures.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui Cargo.toml Cargo.lock
git commit -m "Add Workspace inventory navigation"
```

### Task 4: Startup table, grouping and details

**Files:**
- Create: `apps/sweeploom-gui/src/screens/startup.rs`
- Create: `apps/sweeploom-gui/src/screens/startup_rows.rs`
- Create: `apps/sweeploom-gui/src/screens/startup_detail.rs`
- Create: `apps/sweeploom-gui/src/screens/startup_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/mod.rs`

**Interfaces:**
- Consumes: `StartupReport`, `InventoryCache`, current `ProcessSnapshotSet`, `sample_period`.
- Produces: stable `StartupRow`, `StartupGroup::{Source, Scope}`, running-state matching and detail selection by entry ID.

- [ ] **Step 1: Write row-model tests**

Cover quoted executable resolution, redaction, missing target, no image-name-only process match, stable equal-metric sorting and grouping. A matched process joins by normalized absolute executable path and current PID; its `ProcessKey` is retained for Inspector opening.

- [ ] **Step 2: Verify failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui startup_rows`
Expected: startup row model is missing.

- [ ] **Step 3: Implement the full-height UI**

Use a toolbar with search, Source/Scope segmented grouping and Refresh. Build group headers plus virtualized service rows inside `widgets::fit::trailing`; only the results scroll. Columns adapt at 880 px. Disk deltas divide by `sample_period`; network cells show observed receive/send totals and say so on hover. Unknown metrics use `—`, never zero.

A row gets hover fill, pointing cursor, selection and a chevron. The detail window shows source, scope, trigger, enabled/unreadable state, redacted command, resolved executable and resources. Open Process appears only with a valid `ProcessKey`; Open Location appears only for a real entry/executable path.

- [ ] **Step 4: Run interaction and layout tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui startup`
Expected: all row, redaction, modal and 880 x 600 layout tests pass.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/screens/startup*.rs apps/sweeploom-gui/src/screens/mod.rs
git commit -m "Show startup programs and resources"
```

### Task 5: Services table, shared hosts and detailed descriptions

**Files:**
- Create: `apps/sweeploom-gui/src/screens/services.rs`
- Create: `apps/sweeploom-gui/src/screens/services_rows.rs`
- Create: `apps/sweeploom-gui/src/screens/service_detail.rs`
- Create: `apps/sweeploom-gui/src/screens/services_tests.rs`
- Modify: `apps/sweeploom-gui/src/screens/mod.rs`

**Interfaces:**
- Consumes: `ServiceReport`, `service_explanation`, process snapshots and optional current GPU per-PID data.
- Produces: `ServiceGroup::{Status, Host}`, shared-host resource labels and detail selection by service short name.

- [ ] **Step 1: Write shared-host tests**

Create two services on PID 100 and one on PID 200. Assert that host grouping emits one host-total resource block for PID 100, individual rows do not claim exclusive resources, and summing per-service values is not used anywhere. Test stopped services with PID 0 show no process metrics.

- [ ] **Step 2: Verify failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui services_rows`
Expected: services row model is missing.

- [ ] **Step 3: Implement services UI and detail**

Provide search, Status/Host grouping and Refresh. The virtualized full-height table shows service, status, start type, PID/host, CPU, memory, disk and observed network. Host-shared cells use `host total` in hover text and grouping headers; unknown values remain `—`.

The detail window shows short/display names, status, start type, account, dependencies, redacted binary command, Windows description and curated SweepLoom explanation when available. Link a running host to the existing process Inspector. Show current GPU percentage only if `vitals.latest()` already contains that PID; do not start a second GPU recorder.

- [ ] **Step 4: Run service and viewport tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui services`
Expected: all pass, including unknown descriptions, partial metadata and 880 x 600 scrolling.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/screens/services*.rs apps/sweeploom-gui/src/screens/service_detail.rs apps/sweeploom-gui/src/screens/mod.rs
git commit -m "Show Windows services and host load"
```

### Task 6: Render, real-data and release verification

**Files:**
- Modify: `apps/sweeploom-gui/src/shots_setup.rs`
- Modify: `apps/sweeploom-gui/src/shots_list.rs`
- Create: fixed Startup/Services fixtures under `apps/sweeploom-gui/src/shots_fake.rs` if required by existing shot patterns.

- [ ] **Step 1: Add render fixtures and visual assertions**

Pin representative Startup and Service reports for shot tours only. Include stopped/running services, a three-service `svchost` group, an unreadable startup entry and long paths. Add default and 880 px shots for both screens and each detail window.

- [ ] **Step 2: Run formatting and strict static checks**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu fmt --all -- --check`
Run: `cargo +1.97.1-x86_64-pc-windows-gnu clippy --workspace --all-targets -- -D warnings`
Run: `git diff --check`
Expected: all exit zero.

- [ ] **Step 3: Run the complete suite**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test --workspace`
Expected: zero failures; platform-specific tests are skipped only where unsupported.

- [ ] **Step 4: Inspect real data and release UI**

Build with `cargo +1.97.1-x86_64-pc-windows-gnu build --release -p sweeploom-gui --bin sweeploom-gui`.
Close old project executables and launch this exact binary. Verify real Startup sources and scheduled tasks, stopped services, a shared `svchost` host, search, grouping, details, stable live refresh and internal scrolling. Check the Windows lock state before claiming mouse verification.

- [ ] **Step 5: Commit and publish**

```bash
git add apps/sweeploom-gui/src/shots_setup.rs apps/sweeploom-gui/src/shots_list.rs apps/sweeploom-gui/src/shots_fake.rs
git commit -m "Verify Workspace inventory screens"
git push origin main
```

Report the exact commit, executable, test counts and any blocked live verification. Leave unrelated untracked `audit/` and `docs/superpowers/plans/2026-12-22-applydjinn-focused-marketplace.md` untouched.
