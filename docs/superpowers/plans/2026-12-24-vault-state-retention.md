# Vault State Retention Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Keep a configured or unlocked Vault from appearing forgotten during initial loading and transient local session-file failures while preserving every explicit lock rule.

**Architecture:** Propagate session-file I/O errors through the vault crate instead of collapsing them into an absent session. Change the GUI session API to `Result`, add an explicit initial-loading screen and retain the last safe state on failed background loads.

**Tech Stack:** Rust 1.97.1, `sweeploom-vault`, egui, existing worker `Job::Load` flow.

## Global Constraints

- A definitively absent or expired session still means locked.
- A key that cannot be opened never authorizes vault operations.
- Explicit user/OS/drive/idle locks remain immediate.
- Do not persist secrets or change auto-lock defaults.

---

### Task 1: Preserve session-file I/O errors

**Files:**
- Modify: `crates/sweeploom-vault/src/session_files.rs`
- Modify: `crates/sweeploom-vault/src/session_v2.rs`
- Test: `crates/sweeploom-vault/src/session_tests.rs`

**Interfaces:**
- Produces: `wire::read_v2(path) -> Result<Option<SessionV2>>`, `wire::read_touch(path) -> Result<Option<Touch>>`, and `Layout::last_used(...) -> Result<i64>`.
- Consumes: existing `Error::Io`, `Result<T>`, and atomic session files.

- [ ] **Step 1: Write the failing regression test**

Add a test that saves a session, makes its parent directory unreadable using a platform-safe test hook, and asserts that `load_at` returns `Err(Error::Io(_))`, not `Ok(None)`. If direct permissions are unreliable on Windows, factor the file-read seam:

```rust
fn read_session(path: &Path) -> Result<Option<SessionV2>> {
    wire::read_v2_with(path, |path| std::fs::read(path).map_err(Error::Io))
}
```

Test the seam with `Err(std::io::Error::new(ErrorKind::PermissionDenied, "busy"))` and assert an I/O error.

- [ ] **Step 2: Run the test and verify failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-vault transient_session_read -- --nocapture`
Expected: failure because `read_v2` currently returns `Option` and discards `std::fs::read` errors.

- [ ] **Step 3: Implement error propagation**

Use this behavior for both wire readers:

```rust
pub(super) fn read_v2(path: &Path) -> Result<Option<SessionV2>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::Io(error)),
    };
    Ok(serde_json::from_slice(&bytes)
        .ok()
        .filter(|session: &SessionV2| session.version == 2))
}
```

Propagate with `?` through `load_at`, `last_used`, `touch_at` and `session_info`. Malformed content remains `Ok(None)`; only local I/O failure becomes an error.

- [ ] **Step 4: Run vault tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-vault`
Expected: all vault tests pass, including lock-during-touch and idle-expiry tests.

- [ ] **Step 5: Commit**

```bash
git add crates/sweeploom-vault/src/session_files.rs crates/sweeploom-vault/src/session_v2.rs crates/sweeploom-vault/src/session_tests.rs
git commit -m "Preserve Vault session read errors"
```

### Task 2: Make GUI session reads distinguish locked from unavailable

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/vault_api.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_api_real.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_fake_api.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_run.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_tick.rs`
- Test: `apps/sweeploom-gui/src/screens/vault_ui_tests.rs`

**Interfaces:**
- Produces: `VaultApi::session(&self) -> Res<Option<SessionState>>`.
- Consumes: Task 1's propagated `Error::Io` converted through `Fail::from`.

- [ ] **Step 1: Add failing fake-API tests**

Use a fake whose session answer is `Err(Fail::other("temporarily unavailable"))`. Start with `screen.unlocked = true`, call `watch_session`, and assert `screen.unlocked` remains true. A second fake returns `Ok(None)` and must produce `VaultStatus::Locked`.

- [ ] **Step 2: Verify failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui vault_session_unavailable -- --nocapture`
Expected: failure because `session()` returns `Option` and every `None` calls `lock_now`.

- [ ] **Step 3: Implement the `Result` API and match all outcomes**

```rust
match self.api.session() {
    Ok(Some(state)) => {
        self.locks_at = state.locks_in.map(|left| now + left);
        self.error = None;
    }
    Ok(None) => {
        let idle = self.locks_at.is_some_and(|at| now >= at);
        self.lock_now(if idle { LockReason::Idle } else { LockReason::User });
        return;
    }
    Err(_) => {
        self.next_check = Some(now + WATCH);
        ctx.request_repaint_after(WATCH);
        return;
    }
}
```

`RealApi::session` returns `Ok(layout.load_session_with(...)?)`; worker `load` becomes `Res<Done>` and calls `api.session()?`. NoApi and fake backends return `Ok` with their previous optional value.

- [ ] **Step 4: Run focused tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui vault_`
Expected: focused Vault tests pass; an explicit `Ok(None)` still locks.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/screens/vault_api*.rs apps/sweeploom-gui/src/screens/vault_fake_api.rs apps/sweeploom-gui/src/screens/vault_run.rs apps/sweeploom-gui/src/screens/vault_tick.rs apps/sweeploom-gui/src/screens/vault_ui_tests.rs
git commit -m "Keep Vault open through transient reads"
```

### Task 3: Remove false first-run rendering and preserve folder errors

**Files:**
- Modify: `apps/sweeploom-gui/src/screens/vault_status.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_state.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_cards.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_apply.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_apply_fail.rs`
- Modify: `apps/sweeploom-gui/src/screens/vault_lock.rs`
- Modify: `apps/sweeploom-gui/src/app_tray.rs`
- Test: `apps/sweeploom-gui/src/screens/vault_state_tests.rs`

**Interfaces:**
- Produces: `VaultStatus::Loading`, `VaultScreen::settled: bool`, and a loading card with Retry when `VaultScreen::error` is set.
- Consumes: Task 2's `Done::Failed { label: "load", .. }` path.

- [ ] **Step 1: Write failing tests**

Assert that a default real-shaped screen with `settled == false` reports `Loading`, not `NoVault`; `Done::Loaded` sets `settled`; and a failed initial load never invents `Create your vault`. Also test that a folder-pointer save failure is displayed by `chosen`.

- [ ] **Step 2: Verify failure**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui vault_initial_load -- --nocapture`
Expected: `VaultStatus::NoVault` is returned before the first result.

- [ ] **Step 3: Implement loading and failure states**

Add `settled: bool` defaulting to false; set it to true in `for_tests` so existing no-disk fixtures keep their explicit state. Set it in `on_loaded`. In `status`, check it before `NoVault`:

```rust
if self.unlocked {
    // existing unlocked branch
} else if !self.settled && self.folder.trim().is_empty() {
    VaultStatus::Loading
} else if self.runner.unlocking() {
    VaultStatus::Unlocking
} else {
    // existing branches
}
```

`cards::loading` draws a spinner while no error exists and a concise error plus Retry otherwise. Retry calls `reload()`. Handle `("load", _)` before the generic `FailKind::Locked` arm: retain unlocked/folder state and set `self.error`; do not call `forget`. In `chosen`, store the `use_folder` error in `card.error` rather than discarding it.

- [ ] **Step 4: Run complete GUI Vault tests and render tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test -p sweeploom-gui vault_`
Expected: all state, interaction and viewport tests pass; no initial first-run flash occurs in the render fixture.

- [ ] **Step 5: Commit**

```bash
git add apps/sweeploom-gui/src/screens/vault*.rs apps/sweeploom-gui/src/app_tray.rs
git commit -m "Retain Vault state during loading"
```

### Task 4: Verify and integrate

**Files:**
- Modify only if a regression requires it: files from Tasks 1–3.

- [ ] **Step 1: Run formatting and strict checks**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu fmt --all -- --check`
Run: `cargo +1.97.1-x86_64-pc-windows-gnu clippy --workspace --all-targets -- -D warnings`
Expected: both exit zero.

- [ ] **Step 2: Run full tests**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu test --workspace`
Expected: zero failures.

- [ ] **Step 3: Build and exercise release**

Run: `cargo +1.97.1-x86_64-pc-windows-gnu build --release -p sweeploom-gui --bin sweeploom-gui`
Launch `target/release/sweeploom-gui.exe`. Verify initial Vault loading, saved-folder restoration, unlocked-session restoration, explicit lock and OS lock. Do not inspect or print vault secrets.

- [ ] **Step 4: Check and commit integration fixes**

Run: `git diff --check`
Commit only verified fixes with message `Verify Vault state retention`.
