# Phase 0: consent fix, drive identity, strip Hello from drive copies

Part of the PQ-keys design set. Overview, decisions and phases: [README.md](README.md).
Next: [02-vault-v3.md](02-vault-v3.md). Later users of this work: [03-drive-encryption.md](03-drive-encryption.md), [04-key-import.md](04-key-import.md), [05-ai-key-use.md](05-ai-key-use.md).

Phase 0 has three fixes. They are independent of each other and of the vault format change. Ship them first, in this order of value: (1) self-approval, (2) `MarkerOnly`, (3) `hello[]` strip. None of them changes the vault file format version.

## Decisions this doc assumes

| ID | Assumption (the recommended option) | If the owner picks otherwise |
|---|---|---|
| D4 | Strip `hello[]` from drive copies and offer to rotate the vault key. | If "no": drop section 3. Drive copies keep `hello[]` and the Hello v1 RSA slot stays exposed to a future quantum attacker who holds a stick. |
| D5 | Windows Hello for every approval where Hello exists. Otherwise a click with a warning. CLI `approve` needs Hello or a passphrase typed on a real console. | If the owner wants click-only approvals: keep the control pipe and the image check (section 1.3), drop section 1.4. The self-approval hole through the CLI then stays open. |

Other decisions (D1-D3, D6-D8) do not change Phase 0.

---

## 1. Self-approval hole

### 1.1 The problem (verified on build2 at 79364f3)

A human gate exists for `vault_token` and `vault_create_passkey`. An agent can pass it alone:

- `crates/sweeploom-vault/src/consent.rs:62-64`: `approve(dir, id)` calls `decide(dir, id, "approved")`.
- `consent.rs:94-99`: `decide` only checks that `<id>.json` exists, then writes the word `approved` into `<id>.decision`.
- `consent.rs:73-92` and `102-113`: `wait` accepts any `<id>.decision` file whose content is `approved`. There is no proof of who wrote it.
- `crates/sweeploom-cli/src/cmd_vault.rs:27` and `121-132`: `sweeploom vault approve <id>` calls `approve` and checks nothing.
- `apps/sweeploom-gui/src/screens/vault_api_real.rs:213-218`: the GUI writes the same file.

Attack, with only documented interfaces: the agent calls `vault_token`, runs `sweeploom vault pending`, then runs `sweeploom vault approve <id>`. Or it writes `<id>.decision` itself. Every gate built on `consent.rs` is a speed bump today.

### 1.2 Honest limit (put this in docs/SAFETY.md and docs/MCP.md)

This fix closes the documented interfaces only. A process running as the same Windows user can still:

- call `CryptUnprotectData` on the session file and decrypt the vault (DPAPI user scope, `cmd_vault_seal.rs:14`; session saved at `vault_api_real.rs:48`);
- read GUI memory;
- drive the GUI through UI Automation (eframe is built with `accesskit`).

Windows has no boundary between processes of one user. So Phase 0 is a policy boundary, not a crypto boundary. Hello is a bool returned to a same-user process (`UserConsentVerifier`), so it is strong but not formal. Stronger levels (use-only wrap, separate Windows account) are in [05-ai-key-use.md](05-ai-key-use.md).

Also state: `vault_token` still returns the plaintext token after approval. "Use without seeing" does not cover tokens in v1.

### 1.3 Design: GUI control pipe, no decision files

**Remove decision files.** After this change nothing in `<dir>/vault-pending/` can approve anything. `consent.rs` keeps only the request description file (`<id>.json`) so the GUI can show the banner and `vault pending` can list it. `decide`, `approve`, `deny` and `read_decision` are deleted from the public API. A stray `<id>.decision` file is ignored and removed by the existing cleanup (`consent.rs:116`).

**Control pipe.** The GUI process owns the decision. Wire format and framing are shared with [05-ai-key-use.md](05-ai-key-use.md) section 7 ("Control pipe and tickets"), so build it once.

- Name: `\\.\pipe\sweeploom-keyd-<SID>` (current user SID in the name). Unix: socket in the user runtime dir, mode 0600.
- Created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, DACL `D:P(A;;GA;;;SY)(A;;GRGW;;;<user SID>)` (no BA, unlike `crates/sweeploom-disks/src/win/pipe.rs:23`).
- If `FIRST_PIPE_INSTANCE` fails, the GUI shows a warning and does not fall back silently. A squatter must not collect requests.
- Framing: JSON lines, 1 MiB cap, as in `disks/src/win/pipe.rs:28-50`.
- The pipe code is a generalisation of `disks/src/win/pipe_sys.rs` (`CreateNamedPipeW`, `GetNamedPipeClientProcessId` at 181-185, `image_of` at 251-268). The workspace forbids `unsafe` (`Cargo.toml:92`), so the FFI lives in `sweeploom-oskit` (`src/pipe.rs`, feature `pipe`).

**Server check by the client.** The MCP process (the waiting side) connects as a client and verifies the server before sending anything:

1. `GetNamedPipeServerProcessId`, then `image_of(pid)`; the image path must equal the installed SweepLoom GUI exe (pattern at `pipe.rs:52-62`).
2. The server process must run under the same SID as the client.

If either check fails, the tool returns "SweepLoom GUI not found; open it to approve" and never falls back to files.

**Message flow:**

```
MCP/CLI waiter -> {"v":1,"op":"consent","id":"<id>","kind":"token|passkey","name":"...","client_pid":N}
GUI shows the banner (existing 2-step card, REVIEW_DELAY 1 s, vault_approvals.rs:17)
GUI after Hello (or click) -> {"v":1,"ok":true,"result":"approved|denied|timeout"}
```

- The waiter blocks on the pipe, not on a poll of the directory. Timeout stays as today.
- The GUI fills `PendingRow.process` from the pipe client PID (today always `None`, `vault_api_more.rs:104`).
- The request id and the displayed name come from the GUI's own record of the pipe message, not from a file an agent can edit. Banner text is cleaned with `plain()`.
- Limits: at most 5 pending cards; a 60 s timeout is logged as `timeout`; 3 denials in 60 s from one client chain auto-deny for 5 minutes (anti prompt-spam, approval fatigue).

**GUI side (D5).** `vault_api_real.rs:213` `decide` stops writing files. It sends the answer into the in-memory channel that the pipe handler waits on. Where Hello exists it calls `sweeploom_oskit::hello::verify(message, hwnd)` first. Message example: `Allow SweepLoom to release the token "github" to an app (once)`. Without Hello: click after the one-second delay, with a visible warning that anything running as you can click this button.

`hello::verify` is new, in `crates/sweeploom-oskit/src/hello.rs` (next to `:52`), behind the `ui` feature. It uses `IUserConsentVerifierInterop::RequestVerificationForWindowAsync` with `windows` features `Security_Credentials_UI` and `Win32_System_WinRT`. **Verify** that these features and the unpackaged-egui call work (spike S1 in [05-ai-key-use.md](05-ai-key-use.md)). Put Hello behind a trait so tests can stub it.

### 1.4 CLI `sweeploom vault approve`

`cmd_vault.rs:121-132` changes to:

1. If Hello is available: call `oskit::hello::verify`. Needs a window handle; use the console window or a small foreground helper. **Verify** that this works from a console process.
2. Otherwise: require the vault passphrase typed on a real console. Refuse when stdin is not a terminal (`IsTerminal`), and read with a no-echo prompt.
3. Ignore `SWEEPLOOM_VAULT_PASSPHRASE` (`cmd_vault.rs:145-150`) for `approve`. Also ignore `SWEEPLOOM_VAULT_SECRET`.
4. After success, send the decision over the control pipe. If the GUI is not running, approve is not possible and the command says so. Files are never used.

Docs warn: `SWEEPLOOM_VAULT_PASSPHRASE` must never be in an agent's environment, because an agent that has it can unlock the vault by itself.

`sweeploom vault deny` and `pending` stay allowed to anyone. They only remove access or show metadata.

### 1.5 File-level changes

| File | Change |
|---|---|
| `crates/sweeploom-vault/src/consent.rs` | Delete `decide`/`approve`/`deny`/`read_decision`; `wait` talks to a `ConsentChannel` trait (pipe in prod, in-process in tests). Keep request file write and cleanup. |
| `crates/sweeploom-vault/src/lib.rs` | Update exports. |
| `crates/sweeploom-oskit/src/pipe.rs` (new, feature `pipe`) | Multi-instance server, DACL builder, `client_pid`, `server_pid`, `image_of`, `current_sid`. |
| `crates/sweeploom-oskit/src/hello.rs` | `verify(message, hwnd) -> Result<bool, HelloError>`. |
| `crates/sweeploom-cli/src/control.rs` (new) | Pipe client with the server image and SID check. |
| `crates/sweeploom-cli/src/mcp_vault.rs` (and the callers of `consent::wait`; **verify** exact file) | Use the control client. |
| `crates/sweeploom-cli/src/cmd_vault.rs:121-150` | New `approve` as in 1.4. |
| `apps/sweeploom-gui/src/screens/vault_api_real.rs:213-218` | `decide` uses the channel and Hello. |
| `apps/sweeploom-gui/src/screens/vault_api_more.rs:104` | Fill `PendingRow.process`. |
| `apps/sweeploom-gui/src/keyd/` (new, `control.rs` only in Phase 0) | Pipe server thread. Phase 3 adds tickets to the same pipe. |
| `docs/SAFETY.md`, `docs/MCP.md:140-168`, `docs/CLI.md` | Honest limit, new approve rules, env var warning, `vault_token` returns plaintext. |

Keep every file under 300 lines. No tokio (banned, `deny.toml:14`); use std threads.

### 1.6 Tests

- `sweeploom vault approve` with no TTY and no Hello fails.
- `sweeploom vault approve` with `SWEEPLOOM_VAULT_PASSPHRASE` set but no TTY still fails.
- A hand-written `<id>.decision` containing `approved` does not release `vault_token`.
- Pipe client refuses a server whose image path differs, and a server under another SID.
- Second pipe instance with the same name: `FIRST_PIPE_INSTANCE` failure is reported, no silent fallback.
- Pipe frames above 1 MiB close the connection; malformed JSON is refused.
- Pending cap (5), timeout (60 s) and denial backoff.
- The existing MCP tests (`mcp.rs:181`, `mcp_vault_tests.rs`) keep passing, using the in-process test approver. Surface tests (`surface.rs:277`) stay unchanged in Phase 0 (no new tools).
- GUI: card delay test (`vault_approvals.rs:220`) still passes; Hello stubbed.
- Windows integration (`#[ignore]`): real pipe, image check against the built GUI exe.

### 1.7 Migration and rollout

- Old CLI plus new GUI (or the reverse) cannot approve each other: the pipe is new. The error says "update SweepLoom".
- Pending request files left by an old version are ignored and cleaned at start.
- This fix does not need a vault format change and can ship alone.

---

## 2. `MarkerOnly` becomes `NeedsConfirm` for plain drives

### 2.1 The problem

`apps/sweeploom-gui/src/drives/state.rs:111-118`: when the marker in `drive.json` matches but the serial differs, `match_drive` returns `Identity::MarkerOnly`. `is_sure` (`state.rs:95-97`) counts it as sure, so auto-jobs start. The code comment says "imaged or cloned: still the drive".

`drive.json` is plaintext (UUID, label, `created_ms`; `config.rs:98-109`). Anyone can copy `.sweeploom-sync` to another stick. That stick then receives fresh folder copies and fresh vault copies. An attacker can use the vault copies to guess the passphrase offline.

Limit: a sector-level clone also copies the serial, so it still matches `Exact`. No file on a plain USB stick can stop that. Encryption ([03-drive-encryption.md](03-drive-encryption.md)) is what makes such a clone useless.

### 2.2 Change

- `state.rs:111-118`: when the marker matches and the serial differs, return `Identity::NeedsConfirm`.
- `Identity::MarkerOnly` is removed from the enum. [03-drive-encryption.md](03-drive-encryption.md) section 10 also maps the encrypted-drive MAC failure to `NeedsConfirm`, so nothing needs it. **Verify** other users with a grep before deleting: `is_sure` at `:95-97`, `guard_ident.rs`, worker tests.
- `is_sure` then covers `Exact` and `SerialOnly` only. `NeedsConfirm` means: no job runs, no vault copy is written, the GUI shows a prompt.

Prompt text:

> This drive looks like a copy of "Blue stick". Its serial number is different. Use it as "Blue stick"?
> [Use it] [Not this drive]

- **Use it:** the GUI stores the new serial for this drive in `drive-sync.json` (so the next arrival is `Exact`) and then arms the drive. The old serial is kept in a short history list (max 4) so a person who swaps between two sticks is not asked every time. (If a history entry is not wanted, drop it; asking again is safe.)
- **Not this drive:** treat as `NoMatch` for this arrival. Do not remember the answer across removals unless the person ticks "Do not ask again for this stick" (store the serial as ignored).

`NeedsConfirm` already exists for the "serial matches, marker missing" case and already has a prompt path. Reuse it; only the wording differs per reason (add a reason field: `MarkerMissing` / `SerialChanged`).

### 2.3 Files

| File | Change |
|---|---|
| `apps/sweeploom-gui/src/drives/state.rs:78-122` | Return `NeedsConfirm`, add reason, drop `MarkerOnly`. |
| `apps/sweeploom-gui/src/drives/guard_ident.rs` | Pass the reason through. |
| `apps/sweeploom-gui/src/drives/` prompt UI (**verify** which file renders `NeedsConfirm`) | New text for `SerialChanged`, "Use it" saves the serial. |
| `crates/sweeploom-drivesync/src/config.rs` | `serial_history` field (serde default, no version bump needed; **verify** `config_check.rs:131-134` strictness first). |

### 2.4 Tests

Extend the identity matrix test in `state.rs` tests: marker equal and serial different gives `NeedsConfirm` and `is_sure` false. Marker different gives `NoMatch`. `SerialOnly` unchanged. Worker test: an arrival with `SerialChanged` starts no job and writes nothing to the stick; after "Use it" the next arrival is `Exact`.

---

## 3. Strip `hello[]` from vault copies written to drives

### 3.1 The problem

The vault job copies the vault file byte for byte to `.sweeploom-sync\vault\` (`crates/sweeploom-drivesync/src/vault_job.rs:57,136-137`). The file holds the Hello slots (`hello: Vec<HelloSlot>`, `crates/sweeploom-vault/src/store_body.rs:39`). The Hello v1 key is `SHA-256(label ‖ challenge ‖ RSA-2048 signature)` (`hello_slot.rs:26-32`). The RSA public key sits on the PC. A future quantum computer that sees a stick copy and the public key can recover the signature and the DEK. This is a post-quantum hole that disappears if the slot never leaves the PC.

Passphrase and PRF slots stay in the copy. They are needed for restore on another PC.

### 3.2 Change

A drive copy is the vault file with the `hello` array emptied. Nothing else changes. `extra` is kept (`store_body.rs:37-42`). The body is untouched, so there is no re-encryption and no key use; it is a plain header edit and needs no unlock.

New function in the vault crate:

```rust
// crates/sweeploom-vault/src/drive_copy.rs
pub fn drive_copy(bytes: &[u8]) -> Result<Vec<u8>, VaultError>
```

- Parse the outer JSON with the existing strict reader, set `hello` to empty, serialise with the same writer so the result passes `vault_job::structure`.
- It must work for the current header version and also for v3 (see [02-vault-v3.md](02-vault-v3.md)). Do not hard-code the version.
- If the input is not a valid vault file, return an error; the job reports it as a failed check, as today (`vault_job.rs:195-205`).
- Idempotent: stripping a stripped file returns identical bytes.
- The result must still unlock with the passphrase and with a PRF credential. A test proves it.

Hook in the engine: add one field to `RunHooks` (`crates/sweeploom-drivesync/src/report.rs:13-20`):

```rust
/// Vault job: transform the bytes before hashing and writing (strip Hello).
pub prepare_vault: Option<PrepareVault<'a>>,   // fn(&[u8]) -> Result<Vec<u8>, String>
```

In `vault_job.rs`, after `read_source` (line 106) and **before** `hash::of_bytes` (line 109), apply the hook to `bytes`. Everything after uses the stripped bytes: the SHA dedupe against the newest backup (110-116), `verify_vault` (117), and the write. This order matters. If the SHA were taken before the strip, the dedupe would compare the wrong bytes and the first run would never match the stripped backups.

The GUI sets `prepare_vault` in `apps/sweeploom-gui/src/drives/worker_run.rs` (**verify** line; near the existing `verify_vault` setup). Always set it, on every drive, encrypted or not. If the hook is `None` (tests, other callers), behaviour is unchanged. The CLI does not run drive jobs today, so nothing to do there.

### 3.3 One-time rewrite of copies already on drives

Copies written before this change still hold `hello[]`. When a drive arrives and is armed:

- Scan `.sweeploom-sync\vault\vault.slv.*` (names: `vault_keep::list`).
- For each file that has a non-empty `hello`, rewrite it with `drive_copy` through the atomic path: part file, `sync_all`, rename. Keep the file name and mtime semantics of `vault_keep`.
- Do it once per arrival; skip files already stripped. A failure to rewrite one file is a warning, not a stop.
- Honest note: flash storage can keep the old bytes. A rewrite is not a secure erase. This is why 3.4 exists.

### 3.4 Key rotation offer (D4)

Stripping does not undo copies someone already took. The fix for those is to make the old Hello slot useless: rotate the DEK.

- After the first strip of any drive, show a one-time card: "Older copies of your vault on drives contained your Windows Hello unlock data. To make those copies useless, rotate the vault key. Hello and passkey unlock must be set up again after that." Buttons: [Rotate now] [Later].
- "Rotate" calls the existing rotate in `items_rekey.rs`. State exactly what it does: it clears the PRF and Hello slots (`items_rekey.rs:205-206`). The person must re-enrol security keys and Hello after it.
- Rotation also makes old stick copies un-openable by anyone who only has an old Hello signature. Old copies still open with the **old passphrase** (passphrase slot unchanged unless the person also changes it). Say so. A passphrase change is a separate action (prompt to delete old copies, see the "Stick + passphrase" row in [03-drive-encryption.md](03-drive-encryption.md) section 10).
- The backup name used by `items_rekey.rs:196-198` is a vault concern; see [02-vault-v3.md](02-vault-v3.md) for the generalised backup naming. Phase 0 uses the current code path unchanged.

If D4 is "no", the rotation card and section 3 are dropped.

### 3.5 Files

| File | Change |
|---|---|
| `crates/sweeploom-vault/src/drive_copy.rs` (new) | `drive_copy`, plus `has_hello(bytes) -> bool`. |
| `crates/sweeploom-vault/src/lib.rs` | Export both. |
| `crates/sweeploom-vault/src/drive_copy_tests.rs` (new) | See 3.6. |
| `crates/sweeploom-drivesync/src/report.rs:13-20` | `RunHooks.prepare_vault`. |
| `crates/sweeploom-drivesync/src/vault_job.rs:106-116` | Apply before the hash. |
| `crates/sweeploom-drivesync/src/vault_keep.rs` (**verify** name) | Helper for the one-time rewrite. |
| `apps/sweeploom-gui/src/drives/worker_run.rs` | Set `prepare_vault`; run the rewrite on arrival. |
| `apps/sweeploom-gui/src/screens/` rotation card (**verify** best home: vault screen) | One-time card and Rotate button. |
| every `RunHooks { .. }` construction in tests | Add `prepare_vault: None`. |
| `docs/SAFETY.md`, `docs/FAQ.md` | What a drive copy contains and what it does not. |

### 3.6 Tests

- `drive_copy` removes all Hello slots, keeps passphrase and PRF slots, keeps `extra`, leaves the body bytes identical.
- The stripped file passes `vault_job::structure` and opens with the passphrase (same DEK).
- Idempotent, and rejects non-vault input.
- Engine: a vault with `hello[]` produces a stick copy with none; the second run is deduped (same stripped SHA, no new file).
- Engine: `prepare_vault: None` keeps current behaviour (no regressions in `tests_basic`).
- Hook order: a hook that changes bytes changes the SHA used for dedupe (test fails if the SHA were taken first).
- One-time rewrite: old copy with Hello becomes stripped; yank between part file and rename leaves the old file intact; a failing file does not stop the others.
- No-leak scan: after a run, no byte sequence of a planted Hello slot field exists under the stick.

---

## 4. Order and packages

| Step | Content | Model (CLAUDE.md) |
|---|---|---|
| 0a | Control pipe in oskit, consent rewrite, CLI approve, GUI decide, tests (section 1) | opus high (security, subtle) |
| 0b | `MarkerOnly` to `NeedsConfirm` (section 2) | sonnet medium |
| 0c | `drive_copy`, hook, one-time rewrite, rotation card (section 3) | sonnet high |
| 0d | Docs (SAFETY, MCP, CLI, FAQ) | haiku low |

0a, 0b and 0c can run in parallel; they touch different files except `lib.rs` exports and `RunHooks` test constructions. After 0a, an Opus high review checks that no file path can still release a consent. The pipe code from 0a is reused by Phase 3 ([05-ai-key-use.md](05-ai-key-use.md)).

## 5. Crates

No new third-party crates. `windows` (already optional in oskit) gains features `Security_Credentials_UI` and `Win32_System_WinRT` (**verify** they exist in the locked 0.61.3). `windows-sys` 0.61.2 already has `Win32_System_Pipes` and `Win32_Security_Authorization`. `subtle` 2.6 is in the lock for constant-time compares if needed. `tokio` stays banned.
