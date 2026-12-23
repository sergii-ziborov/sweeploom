# Disk Clone and Scan Recovery Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make silent read-only scans recoverable and add safe whole-disk cloning to the existing Drives operation flow.

**Architecture:** Reuse `OpClass` / `OpKind`, GUI plans, the elevated helper, PowerShell templates and `OpEvent` progress. Clone carries an optional destination `DiskId` while the form is edited; planning and protocol validation require a real, eligible destination before execution.

**Tech Stack:** Rust, egui, serde, crossbeam-channel, Windows PowerShell and .NET `FileStream`.

## Global Constraints

- Never run a real clone in tests or screenshot tours.
- Revalidate source and destination by disk number, stable identity and size in the elevated helper.
- Never offer the source itself, the system disk, an offline/read-only/managed disk or an undersized disk as destination.
- A cancelled/failed clone is partial; say so and never report it as valid.
- Keep cancellation of non-cancellable operations unchanged when the GUI disconnects.

---

### Task 1: Scan liveness and disconnect recovery

**Files:**
- Modify: `crates/sweeploom-disks/src/helper/run_win.rs`
- Modify: `crates/sweeploom-disks/src/win/ps.rs`
- Test: `crates/sweeploom-disks/src/helper/tests.rs`
- Test: `crates/sweeploom-disks/src/win/ps_tests.rs`

**Interfaces:**
- Produces: `controls(pipe, cancel, cancel_on_eof)` sets `cancel` on EOF only when `cancel_on_eof` is true.
- Produces: periodic `PsLine::Progress(None, waiting_text)` while PowerShell is silent; no fabricated percentage.

- [ ] **Step 1: Write failing tests**

Add a test that drives the control loop to EOF with `cancel_on_eof = true` and asserts that the flag becomes set. Add the same test with `false` and assert it remains clear. Add a timing test for the waiting-status scheduler: no event before the interval, one event after it, and the timer reset after real output.

```rust
assert!(cancel_on_disconnect(OpKind::Check));
assert!(!cancel_on_disconnect(OpKind::Format {
    fs: FsChoice::Ntfs, label: String::new(), quick: true, unit: None,
}));
assert_eq!(waiting_text(15), Some("Windows is still working; no new progress has been reported."));
```

- [ ] **Step 2: Run the tests and verify RED**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked helper::tests win::ps::tests`
Expected: compilation failure or assertions because disconnect cancellation and waiting status do not exist.

- [ ] **Step 3: Implement minimal recovery**

Pass `plan::cancellable(&request.op)` into `controls`. Set the flag when the read loop ends only for that class. In `ps::run`, track `last_output = Instant::now()` and emit a `Progress` event with `pct: None` after 15 seconds without output; reset the clock for every stdout/stderr line and after emitting the waiting status.

```rust
if last_output.elapsed() >= WAITING_STATUS {
    on_line(PsLine::Progress(None, WAITING_TEXT.to_owned()));
    last_output = Instant::now();
}
```

- [ ] **Step 4: Run focused tests and verify GREEN**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked`
Expected: all disk-crate tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/sweeploom-disks/src/helper/run_win.rs crates/sweeploom-disks/src/helper/tests.rs crates/sweeploom-disks/src/win/ps.rs crates/sweeploom-disks/src/win/ps_tests.rs
git commit -m "Recover silent scans when the GUI disconnects"
```

### Task 2: Clone model, eligibility and plan

**Files:**
- Create: `crates/sweeploom-disks/src/clone.rs`
- Modify: `crates/sweeploom-disks/src/lib.rs`
- Modify: `crates/sweeploom-disks/src/model_ops.rs`
- Modify: `crates/sweeploom-disks/src/plan.rs`
- Modify: `crates/sweeploom-disks/src/safety.rs`
- Modify: `crates/sweeploom-disks/src/safety_checks.rs`
- Modify: `crates/sweeploom-disks/src/protocol.rs`
- Modify: `crates/sweeploom-disks/src/protocol_check.rs`
- Modify: `crates/sweeploom-disks/src/fake_ops.rs`
- Test: `crates/sweeploom-disks/src/plan_tests.rs`
- Test: `crates/sweeploom-disks/src/protocol_tests.rs`

**Interfaces:**
- Produces: `OpClass::Clone` and `OpKind::Clone { destination: Option<DiskId> }`.
- Produces: `clone::destinations(snapshot, source) -> Vec<Disk>` and `clone::destination_block(source, destination) -> Option<Block>`.
- Produces: plans whose warning and byte count refer to the destination and whose token is `DISK n` of the destination.

- [ ] **Step 1: Write failing eligibility and plan tests**

Use the two-disk fake snapshot. Assert that a same/larger ordinary destination is offered, while source/system/offline/read-only/managed/smaller destinations are rejected with explicit rules. Assert that a valid clone plan has `erases == Some(destination.size)`, `token == Some(format!("DISK {}", destination.id.number))`, and `cancellable == true`.

```rust
let plan = plan::plan(&snapshot, &OpKind::Clone {
    destination: Some(destination.id.clone()),
}, &source_target, None).unwrap();
assert_eq!(plan.token.as_deref(), Some("DISK 1"));
assert_eq!(plan.erases, Some(destination.size));
assert!(plan.cancellable);
```

Add a protocol round-trip for the new variant and a rejection for `destination: None` at execution-validation time.

- [ ] **Step 2: Run the tests and verify RED**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked clone`
Expected: compilation failure because `Clone` and `clone::destinations` do not exist.

- [ ] **Step 3: Implement model and planning**

Add the variants and exhaustive-match arms. In `clone.rs`, keep destination policy independent of UI. In `plan::resolve`, resolve clone as a whole disk with no partition. In `plan::plan`, resolve the destination, reject its block, draw before/after from the destination, set its size as erased and its number as the typed token. In `safety`, permit clone only for `Spot::Disk` on Windows and preserve source offline/read-only/managed refusals. In `fake_ops`, copy partition layout while retaining destination identity and capacity.

```rust
OpKind::Clone { destination } => {
    let destination = destination.as_ref().ok_or_else(|| changed(
        "Choose a destination disk; nothing was done."
    ))?;
    // Resolve by stable identity, apply destination_block, then build destination warnings.
}
```

- [ ] **Step 4: Run tests and verify GREEN**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked`
Expected: all disk-crate tests pass, including clone plan and protocol cases.

- [ ] **Step 5: Commit**

```bash
git add crates/sweeploom-disks/src
git commit -m "Add validated whole-disk clone plans"
```

### Task 3: Clone execution with real progress

**Files:**
- Modify: `crates/sweeploom-disks/src/helper/decide.rs`
- Modify: `crates/sweeploom-disks/src/helper/execute.rs`
- Modify: `crates/sweeploom-disks/src/win/ps_scripts.rs`
- Modify: `crates/sweeploom-disks/src/win/ps_tests.rs`
- Modify: `crates/sweeploom-disks/src/helper/env_tests.rs`
- Modify: `crates/sweeploom-disks/src/helper/tests.rs`
- Modify: `crates/sweeploom-disks/src/fake.rs`

**Interfaces:**
- Consumes: `OpKind::Clone { destination: Option<DiskId> }` and clone plans from Task 2.
- Produces: `SL_DEST`, `SL_DEST_ID`, `SL_DEST_SIZE`, `SL_DEST_STYLE`; `clone_progress` events converted into byte-based `OpEvent::Progress`.

- [ ] **Step 1: Write failing execution-template tests**

Assert that clone uses no partition prologue, validates destination identity and capacity, refuses a protected destination, uses bounded chunks, flushes and reports real `done` / `total` bytes. Assert that timeout is 24 hours and that clone is cancellable. Assert `run_line` names source and destination.

```rust
let script = script_for(&clone_op);
assert!(script.contains("Get-Disk -Number ([uint32]$env:SL_DEST)"));
assert!(script.contains("throw 'protected destination'"));
assert!(script.contains("FileStream"));
assert!(script.contains("Flush"));
assert!(!script.contains("partition moved"));
```

- [ ] **Step 2: Run the tests and verify RED**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked clone`
Expected: missing clone match arms and script assertions fail.

- [ ] **Step 3: Implement the copy template and event mapping**

Add destination environment values. Build a PowerShell template from constants only. Re-read both disks, compare identity and size, reject destination system/read-only/managed/source equality, set destination offline, copy with an 8 MiB buffer and emit progress every 64 MiB. Flush on success; restore destination online after ordinary completion/error. A killed cancellation leaves it offline and partial. Map `clone_progress` to:

```rust
OpEvent::Progress {
    pct: Some(done as f32 * 100.0 / total as f32),
    text: format!("Copied {} of {}", size_text(done), size_text(total)),
}
```

On clone failure append: `The destination may contain a partial clone and may be offline.` Do not change `expected` to claim sector verification; successful completion means the copy and flush completed.

- [ ] **Step 4: Run tests and verify GREEN**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked`
Expected: all disk-crate tests pass without opening a physical disk.

- [ ] **Step 5: Commit**

```bash
git add crates/sweeploom-disks/src
git commit -m "Implement cancellable whole-disk copying"
```

### Task 4: Drives action, form and visual verification

**Files:**
- Modify: `apps/sweeploom-gui/src/disks/detail_actions.rs`
- Modify: `apps/sweeploom-gui/src/disks/ops/forms.rs`
- Modify: `apps/sweeploom-gui/src/disks/ops/forms_more.rs`
- Modify: `apps/sweeploom-gui/src/disks/ops/dialog.rs`
- Modify: `apps/sweeploom-gui/src/disks/ops/log.rs`
- Modify: `apps/sweeploom-gui/src/disks/ops/tests.rs`
- Modify: `apps/sweeploom-gui/src/disks/views_tests.rs`
- Modify: `apps/sweeploom-gui/src/disks/view_shot.rs`

**Interfaces:**
- Produces: `Clone disk…` for `Spot::Disk`, `Form::Clone`, and a destination selector with model, disk number and capacity.

- [ ] **Step 1: Write failing GUI tests**

Assert that `actions_for(Spot::Disk)` contains exactly the clone action, the form lists only eligible destinations, `confirm_text` is `Clone`, the warning names the destination, and a fake confirmed run reaches Done. Include a tight-window render that does not panic.

```rust
assert!(actions_for(&Spot::Disk(source)).iter().any(|a| a.label == "Clone disk…"));
request(&mut app, OpClass::Clone, &Selection::Disk(source.id.clone()));
assert_eq!(dialog::confirm_text(&dialog.form), "Clone");
assert!(dialog.plan.as_ref().unwrap().token.is_some());
```

- [ ] **Step 2: Run the tests and verify RED**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui --locked disks::`
Expected: missing clone variants/actions fail compilation or assertions.

- [ ] **Step 3: Implement the action and form**

Add the danger action for whole disks. Populate `Form::Clone` from `clone::destinations`; show a `ComboBox` with `Disk n · model · size`, the live-system consistency note and full-overwrite warning through existing plan parts. Name the destination in `target_name`, add log/protocol labels and keep fake runs non-destructive to real hardware.

- [ ] **Step 4: Run tests and verify GREEN**

Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui --locked disks::`
Expected: all Drives tests pass.

- [ ] **Step 5: Verify formatting, the full suite and Clippy**

Run: `cargo fmt --all -- --check`
Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-disks --locked`
Run: `cargo +stable-x86_64-pc-windows-gnu test -p sweeploom-gui --locked`
Run: `cargo +stable-x86_64-pc-windows-gnu clippy --workspace --all-targets --all-features --locked -- -D warnings`
Expected: zero failures and zero warnings.

- [ ] **Step 6: Commit, build and launch**

```bash
git add apps/sweeploom-gui/src/disks
git commit -m "Add whole-disk cloning to Drives"
CARGO_BUILD_JOBS=4 cargo +stable-x86_64-pc-windows-gnu build --release -p sweeploom-gui --locked
git push origin main
```

Launch the newly built `target/release/sweeploom-gui.exe` and verify its process path, responding state and `SweepLoom` window title. Do not start a real clone.
