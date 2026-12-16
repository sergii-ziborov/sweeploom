# Vault format v3 (one bump)

Part of the PQ-keys design set. See [README.md](README.md) for the overview, decisions D1-D8 and phase order.
Related: [01-phase0-consent.md](01-phase0-consent.md), [03-drive-encryption.md](03-drive-encryption.md), [04-key-import.md](04-key-import.md), [05-ai-key-use.md](05-ai-key-use.md).

This is Phase 1. It depends on nothing. Phases 2a (key import) and 2b (drive encryption) depend on it.
Code references are to branch build2 at 79364f3, all under `crates/sweeploom-vault/src/`.

## 1. Summary

One release changes the vault in four ways. Older builds cannot open the result, so it ships once.

1. **Header v3.** Every key slot gets its own version flag and AAD. The body gets AAD.
2. **Argon2id 64 MiB, t=3, p=1.** The passphrase slot is upgraded on a successful passphrase unlock. New passphrases need 12 characters.
3. **Hello slot v2.** The key mixes in a DPAPI-held pepper.
4. **Body schema 3.** `Entry` gains two private parts: `key` (SSH key, from R2) and `drive` (drive key, from R1). One schema bump for both.

Decisions assumed (see README for the full text):
- **D4 = yes** (the hardening package). If the owner says no: ship body schema 3 only. Keep header `VERSION = 2`, no slot flags, no AAD, the old Argon2 cost and the 8-character minimum. Sections 3, 4 and 5 then drop out. Section 6 stays.
- **D1 = symmetric DMK (A).** `DriveKey` carries a DMK. If the owner picks the ML-KEM mode (B, suite 2) later, it adds fields inside `DriveKey.v`, so this format does not change again.
- **D2** (local DPAPI copy of the drive key) does not change this format. It decides whether the DMK also sits outside the vault.
- **D3** (recovery code): the code is stored in `DriveKey` so the person can show it again after unlocking.

## 2. What exists today (verified)

| Fact | Where |
|---|---|
| Header `VERSION = 2`; a file with `version > VERSION` is `Error::Newer` | `store_body.rs:15`, `store_body.rs:79-81` |
| `FileBody` has the passphrase wrap in the top-level fields, plus `prf: Option<PrfSlot>` and `hello: Vec<HelloSlot>`. Unknown header fields survive in `extra` (flatten). | `store_body.rs:17-43` |
| Argon2id is 19,456 KiB, t=2, p=1 | `crypto.rs:21-27` |
| `crypto::seal` / `open` take no AAD | `crypto.rs:59-78` |
| Minimum passphrase is 8 bytes (`passphrase.len() < 8`) | `store_body.rs:90-98` |
| Hello key is `SHA-256("sweeploom-hello-v1" ‖ challenge ‖ signature)` | `hello_slot.rs:4,26-32` |
| Body schema is 2; `parse` returns `Error::Newer` for anything else; the guard record says "vault format 2" | `body_v2.rs:13,75-96,100-114` |
| `Entry` has `item` and `passkey`; the passkey private part sits outside `Item` | `body_v2.rs:15-19` |
| **Every body write sets `file.version = VERSION`**, also for DEK-only holders (CLI, MCP) | `store_write.rs:79` |
| First write after an upgrade makes `vault.slv.v1-backup.json` when `file.version < VERSION \|\| parsed.schema < SCHEMA` | `store_write.rs:72`, `store_write.rs:116-127`, `items_rekey.rs:196-198` |
| Rotate makes a new DEK, rewraps, and clears `prf` and `hello` | `items_rekey.rs:200-207` |
| `token()` returns `NotToken` for anything but a Token or Password | `store.rs:264-276` |

## 3. The lockout trap and the per-slot flags

### 3.1 The trap

`mutate_shared` writes `file.version = VERSION` on every body write (`store_write.rs:79`). The writer may hold only the DEK (an MCP or CLI session). It cannot rewrap the passphrase slot, because it never saw the passphrase.

If "wraps carry AAD" were inferred from header version 3, this would happen:
1. A v2 vault. An agent session adds an item. Header becomes version 3. The passphrase wrap is still the old no-AAD wrap.
2. The next passphrase unlock opens the wrap **with** AAD. It fails. The person is locked out by the correct passphrase.

### 3.2 The fix: each slot says how it was made

Header version and slot format are independent facts.

| Thing | Flag | Meaning |
|---|---|---|
| Body | header `version >= 3` | Body is sealed with AAD (section 3.3). Written **with** the body, always together. |
| Passphrase slot | new header field `wrap_v`, default 1 | 1 = old, no AAD. 2 = AAD (section 3.3). |
| PRF slot | `PrfSlot.v`, default 1 | Same meaning. |
| Hello slot | `HelloSlot.v`, default 1 | 1 = old SHA-256 key, no AAD. 2 = HKDF with pepper plus AAD (section 5). |

Rules:
- A reader tries a slot only in the form its own flag names. A missing flag means 1.
- A body write (`mutate_shared`) changes the body and `version`. It never touches slot flags or slot bytes.
- A slot write changes only that slot and its flag. A flag can be raised only by a writer that holds the secret that makes the new wrap (passphrase, PRF output, Hello signature). It is never lowered.
- Slot structs gain `#[serde(default)] v: u8`. This build writes the field. Because a v3 file is refused by older builds at `store_body.rs:79-81`, no older build can rewrite a slot and drop the flag.
- A downgrade of a flag by someone who can edit the file does not help them. A v2 wrap cannot be forged without the key, and a flipped flag makes the wrap fail to open.
- **Raising `version` to 3 always reseals the body with AAD in the same write.** So there is no file that says "3" but holds a no-AAD body. `update_header` on a version-2 file that needs a v2-slot (for example a new Hello slot) first runs the full upgrade of section 7.1. It has the DEK in hand in every such path (`bind_hello`, `bind_prf`).

### 3.3 AAD strings

All are byte strings. `id` is the 16-hex vault id (always present on v3; v1 files get one on first write, `store_body.rs:20`).

```
body        "sweeploom/vault/v3/body\0" ‖ id
pass wrap   "sweeploom/vault/v3/wrap/pass\0" ‖ id ‖ u32le m_kib ‖ u32le t ‖ u32le p ‖ salt
prf wrap    "sweeploom/vault/v3/wrap/prf\0"  ‖ id ‖ credential_id
hello wrap  "sweeploom/vault/v3/wrap/hello\0"‖ id ‖ device
```

- `revision` is not in the AAD. Header-only writes bump it.
- The AAD binds each wrap and the body to one vault and one slot, and the Argon2 parameters to the wrap. It is integrity hygiene, not a quantum fix.
- Code: add `crypto::seal_aad` and `crypto::open_aad` using `chacha20poly1305::aead::Payload`. Keep `seal` and `open` for flag 1 and for files that stay outside this scope (section 9).

## 4. Argon2id upgrade and the passphrase rule

- `KdfParams::PRODUCTION` becomes `{ memory_kib: 65_536, iterations: 3, lanes: 1 }` (`crypto.rs:22-27`). Measured cost is about 0.3-0.6 s; time it on the target laptop in the tests, do not assume.
- Existing vaults keep their stored parameters until upgraded. `unwrap_with` (`store.rs:129-147`) already reads them from the header.
- **Open-time cap.** Refuse a header with `memory_kib > 262_144` (256 MiB), `iterations > 10`, or `lanes > 4`. A crafted file (for example a drive copy) must not stall or exhaust memory. Error: "vault file is not valid".
- **Upgrade on passphrase unlock.** After a successful unlock with the passphrase, if the stored cost is below `PRODUCTION` or `wrap_v < 2`, run the full upgrade (section 7.1). It runs on the worker thread, with a spinner text, not on the UI frame. Failure of the upgrade (`Error::Changed`, read-only folder, disk full) is **not** an unlock failure. The unlock succeeds and the upgrade is retried at the next unlock.
- **Passphrase minimum.** `check_passphrase` (`store_body.rs:90-98`) requires 12 **characters** (`chars().count() >= 12`) for create, change and rotate. Today it counts bytes. Unlock never applies it, so existing passphrases keep working and are not forced to change. The GUI message says why: "12 or more characters, because a copy of your vault can end up on a drive."
- Honest limit: the passphrase is still the weakest part. Argon2 only slows guessing.

## 5. Hello slot v2

- Today (`hello_slot.rs:26-32`) the key is a hash of a deterministic RSA-2048 signature. A quantum attacker who learns the Hello public key can compute the signature and unwrap the DEK.
- v2 key:
  ```
  KEK_hello = HKDF-SHA-256(salt = challenge(32 B),
                           ikm  = u32le len(sig) ‖ sig ‖ pepper(32 B),
                           info = "sweeploom-hello-v2\0" ‖ id ‖ device, L = 32)
  wrap = XChaCha20-Poly1305(KEK_hello, random 24 B nonce, AAD = hello-wrap AAD, DEK)
  ```
- **Pepper.** 32 random bytes, DPAPI-sealed (user scope, entropy `"sweeploom hello pepper v2"‖id`, `UI_FORBIDDEN`) in `%LOCALAPPDATA%\sweeploom\hello-pepper-<id>.key`. It is created at first Hello bind and never roams.
- The vault crate has no FFI. The GUI loads the pepper through `sweeploom_oskit::dpapi` and passes `pepper: Option<&[u8; 32]>` into `bind_hello` and `unlock_hello`. With `None`, only v1 slots work.
- **Upgrade on use.** Hello v1 unlock succeeds, so the signature is in hand. The signature is deterministic for the stored challenge, so the new KEK is derived from the same signature and the pepper. No second Hello prompt. The slot is replaced with `v = 2`, same challenge. This is a slot write (section 3.2) and runs the full upgrade first if the file is still version 2.
- **Pepper lost** (profile reset, new Windows install): the v2 slot cannot open. The person unlocks with the passphrase and the GUI offers to bind Hello again. No data is lost.
- **Never on a drive.** Drive copies drop `hello[]` (Phase 0, see 01-phase0-consent.md, `sweeploom_vault::drive_copy`). That transform must understand the v3 header: drop `hello`, keep `prf`, keep `extra`, change nothing else, need no DEK.
- Honest limit: same-user code can unseal DPAPI and read the pepper. v2 raises the cost for an attacker who only has a copy of the vault and the Hello public key. It is not a boundary against code running as the person. Whether Hello approval is a boundary for agents is in [05-ai-key-use.md](05-ai-key-use.md).
- If a later "use-only wrap" (Phase 4) gets a Hello slot, it must use this v2 form.

## 6. Body schema 3: `Entry.key` and `Entry.drive`

### 6.1 Layout

```rust
pub(crate) struct Entry {
    pub(crate) item: Item,
    pub(crate) passkey: Option<StoredPasskey>,   // unchanged
    pub(crate) key: Option<StoredKey>,           // R2: SSH key, category ssh_key
    pub(crate) drive: Option<StoredDriveKey>,    // R1: drive key, category drive_key
}
```

- `SCHEMA` becomes 3. The guard record reads `"SweepLoom with vault format 3"` (`body_v2.rs:105-107`).
- `parse` accepts schema 1, 2 and 3. It reads 2 and 3 with the same `BodyIn`; `RecordIn` gains `#[serde(default)] key` and `#[serde(default)] drive` (`body_wire.rs`). It writes only 3.
- Schema 3 is always written by this build, even for a vault with no keys. Reason: the header v3 gate already locks older builds out (`store_body.rs:79-81`). A conditional "schema 2 again once the last key is purged" path is extra code on a data-loss path for no benefit. R2's earlier conditional design is dropped.
- New `Category::SshKey` (`ssh_key`) and `Category::DriveKey` (`drive_key`). `CATEGORIES` grows to 9. All exhaustive matches change: `store.rs:243-253` (`kind_name`), and the GUI sites listed in 04-key-import.md. `main_secret_id` returns `None` for both (`body_v2.rs:30-36`), so no health or history checks run on them.
- The private parts stay outside `Item`, like the passkey. So `Item`, `summaries`, `field_secret`, `vault_items` and `vault_token` can never return them. `token()` returns `NotToken` for both kinds. Add tests in `mcp_vault_tests.rs`.
- Every private-part struct has: a hand-written `Debug` that prints only the type name and an id; `Drop` that zeroizes the secret strings and bytes; no `Clone` unless needed; no `Display`.
- Update every `Entry { .. }` constructor: `body_v2.rs:151`, `body_wire.rs:149`, `import_csv.rs:234`, `items_save.rs:60`, `items_util.rs:128`, `login.rs:103`, `store.rs:163`, `store.rs:201`, `store_tests.rs:111`. Add `Entry::plain(item)` so the next field does not touch every site.

### 6.2 `StoredKey` (R2, details in 04-key-import.md)

```json
"key": { "v": 1, "algorithm": "ssh-ed25519", "bits": 256, "source": "openssh",
         "was_encrypted": false,
         "openssh": "-----BEGIN OPENSSH PRIVATE KEY-----\n...\n",
         "cert": null, "imported_ms": 0 }
```

- `openssh` is the canonical **unencrypted** OpenSSH private key. It is the only copy of the private bytes.
- An unknown `v` makes the vault refuse with `Error::Newer`, so a later build cannot silently drop fields.
- Visible fields (type, fingerprint, public key, comment, hosts) are normal Text fields of the `Item`.

### 6.3 `StoredDriveKey` (R1, details in 03-drive-encryption.md)

```json
"drive": { "v": 1,
           "marker": "<uuid of drive.json>",
           "key_id": "<32 hex = 16 bytes>",
           "dmk_b64": "<32 bytes>",
           "recovery_code": "<52 chars Crockford base32 + 2 check chars>",
           "created_ms": 0,
           "last_gen": { "j-ab12cd34": 42 } }
```

- `key_id` is `HMAC-SHA-256(DMK, "sweeploom/drive/v1/key-id")[0..16]`. It is stored so the GUI can match a drive without deriving.
- `recovery_code` is 256 bits (D3). It may be empty if the person declined it.
- `last_gen` is the rollback high-water mark per job id. The sync engine raises it after a run, in one vault write at the end of the run, only when it grew and the vault is unlocked. That makes at most one new vault revision per run. A restore shows it and warns when the stick is older.
- Visible `Item` fields: title "Drive key: <label>", marker, created. No secret field.
- The DMK is not derived from the DEK. It must survive `rotate` (new DEK), so it is just data in the body. Test this.

### 6.4 Interactions

- **Rotate** (`items_rekey.rs`) re-encodes all entries, so `key` and `drive` come along. The new wraps use v2 flags and AAD. `prf` and `hello` are cleared (`items_rekey.rs:205-206`) and must be bound again. Rotate is the answer to "old drive copies carry `hello[]`" (Phase 0 offers it).
- **Trash and purge** work as for other items. A trashed drive key still counts as present for the engine guard in 03 (never fall back to plaintext). Purging a drive key that a connected drive still uses needs a confirm that says "this drive can no longer be read without its recovery code".
- **Backups of the vault on drives** carry both parts inside the body ciphertext. Nothing new is plaintext. Body size grows by about 0.5-7 KB per key.
- **Size.** The body has no hard cap today. Keep a soft check: warn above 4 MiB, because every write rewrites and every drive copy duplicates it.

## 7. Migration and rollback safety

### 7.1 The one upgrade routine

`upgrade_to_v3(folder, dek, passphrase: Option<&str>, params)` runs under `lock::acquire` and the `BUSY` mutex, with the same revision check as `commit` (`store_write.rs:104-114`).

1. Read the header. If `version >= 3` and (no passphrase or `wrap_v == 2` and cost is current), return. Nothing to do.
2. Open the body with the DEK in the form the **current** header says (no AAD when `version < 3`). If this fails, stop, change nothing.
3. Make the backup (7.2), unless a backup was already made in this routine's earlier run for this same file.
4. Reseal the body with the body AAD. Re-encode as schema 3.
5. If a passphrase is given: new random salt, new KEK at `PRODUCTION`, wrap with the pass AAD, `wrap_v = 2`.
6. Set `version = 3`. Leave `prf` and `hello` exactly as they are (their flags say how to read them).
7. `commit` (atomic replace, revision + 1).
8. **Read back** with a fresh `read_file`: open the body with the DEK, and, if the pass slot was rewritten, derive again from the passphrase and unwrap. If either fails, restore the backup over the vault file with `files::replace`, and return `Error::Bad("vault upgrade was undone")`. The person keeps a working vault.

Callers: first passphrase unlock (section 4), first Hello v1 upgrade, `bind_*` on a version-2 file, and `mutate_shared` / `rotate` for DEK-only holders.

For a DEK-only body write (`mutate_shared`) the routine runs steps 1-4 and 6-8 with no passphrase step. The pass slot keeps `wrap_v = 1` and the old cost, and the next passphrase unlock finishes the job. That is the case that used to lock people out (section 3.1).

### 7.2 Backup naming

`backup_v1` is hard-wired to `vault.slv.v1-backup.json` (`store_write.rs:116-127`). With `VERSION = 3`, the triggers at `store_write.rs:72` and `items_rekey.rs:196` would call it for every v2 vault and give it the wrong name.

- Rename to `backup(folder, stem)`. File name `vault.slv.<stem>-backup.json`, then `-<stamp>` if taken (reuse `free_name`).
- Stem choice, computed once from the file as read: `"v1"` if `file.version < 2` or `parsed.schema < 2`; else `"v2"` if `file.version < 3` or `parsed.schema < 3`; else no backup.
- Both triggers become `file.version < 3 || parsed.schema < 3`, and both call the same stem function. A v1 vault upgraded straight to v3 makes one backup ("v1"), not two.
- The backup is a byte copy of the old file. It still opens with the old passphrase at the old, weaker cost. Tell the person where it is, and offer "Delete the old backup" after the first successful unlock on the new build. Do not delete it automatically.
- `Saved.migrated` / the `Option<PathBuf>` return of `mutate` already carries the path to the GUI banner.

### 7.3 Messages and downgrade

- Older builds refuse a v3 vault with `Error::Newer` ("This vault was saved by a newer SweepLoom"). This includes older CLIs and a vault copy opened on another PC.
- Banner after the first upgrade (reuse `Kind::Migrated`, `vault_empty.rs:171-185`): "Your vault now uses the new format. SweepLoom builds older than <version>, including older command-line tools, cannot open it. A copy of the old vault is in <folder>."
- Downgrade path: close SweepLoom, copy the backup over `vault.slv.json`, use the old build. Items added after the upgrade are lost. Document it in `docs/FAQ.md`.

### 7.4 Failure cases to design for

| Case | Result |
|---|---|
| Crash between backup and commit | Extra backup file. Vault unchanged. |
| Crash during `files::replace` | Atomic: old or new file, never half. |
| Two processes upgrade at once | Lock plus revision check. The loser gets `Error::Changed` and retries or skips. |
| Read-back check fails | Backup restored, error shown, vault still opens. |
| Drive copy of a v2 vault, opened by a v3 build | Opens read-only for drive restore (no upgrade runs on a copy; `drive_keys_of_copy` never writes). |
| Header edited to flip a flag | The wrap fails to open. Wrong passphrase error. No data change. |

## 8. File-level change list

**`crates/sweeploom-vault`**
- `Cargo.toml`: add `hkdf = "0.12.4"` (verify the latest 0.12.x; it pairs with the `sha2 0.10.9` and `hmac 0.12.1` already in `Cargo.lock`). `chacha20poly1305 0.10.1`, `argon2 0.5.3`, `zeroize` already present. No `ssh-key` here; parsing is in 04.
- `crypto.rs`: `seal_aad`, `open_aad`, `PRODUCTION`, open-time parameter cap.
- `store_body.rs`: `VERSION = 3`, `wrap_v`, `PrfSlot.v`, `HelloSlot.v`, `check_passphrase` (12 chars).
- `store.rs`: `unwrap_with` reads `wrap_v`; `kind_name` for both new kinds; call the upgrade after a passphrase unlock.
- `store_write.rs`: AAD on seal and open, `upgrade_to_v3`, `backup(folder, stem)`, new triggers at lines 72 and 79.
- `items_rekey.rs`: same triggers (line 196), v2 wraps, keep new parts.
- `body_v2.rs`, `body_wire.rs`: `SCHEMA = 3`, guard text, `Entry.key`, `Entry.drive`, parse/encode.
- `items.rs:14-29`: two categories. `items_view.rs`, `items_save.rs`: new-item and category rules (details in 04).
- `hello_slot.rs`: v2 derivation, pepper parameter, upgrade on use.
- `prf.rs`: AAD, `v`, upgrade on use.
- New: `drive_keys.rs` (`put_drive_key`, `drive_key`, `set_last_gen`, `drive_keys_of_copy(bytes, passphrase)` read-only), `drive_copy.rs` (Phase 0), `v3_migrate_tests.rs`, `drive_keys_tests.rs`.
- Out of scope, verify only: snapshot pins and the outbox (`snap_disk.rs:75,104,124,213,224`) seal under the DEK without AAD. They keep their format and stay readable. Adding AAD there is a separate change.

**`apps/sweeploom-gui`**: pepper adapter in the unlock path (`sweeploom_oskit::dpapi`), upgrade spinner and banner, backup-delete offer, passphrase message. **`crates/sweeploom-cli`**: `cmd_vault.rs` prints the format sentence once after an upgrade; `mcp_vault_tests.rs` new refusal tests. **docs**: `docs/FAQ.md` (downgrade), `docs/SAFETY.md`.

## 9. Test plan

All crypto tests use `KdfParams::FAST` except one timing test at `PRODUCTION`.

**Lockout and flags (the critical set)**
1. v2 fixture, DEK-only `mutate_shared` write, then passphrase unlock still works (the trap in 3.1).
2. v2 fixture, passphrase unlock, upgrade runs: `wrap_v = 2`, cost is `PRODUCTION`, `version = 3`, body has AAD, items intact.
3. After 2, a DEK-only write leaves `wrap_v`, salt and the wrap bytes unchanged.
4. PRF slot v1 and Hello slot v1 stay openable on a v3 file; each is raised only when used.
5. Flip `wrap_v` from 2 to 1 or the reverse in the header: unlock fails, nothing is written.
6. Swap the body between two vaults, swap a wrap between two vaults, swap a PRF wrap for a Hello wrap: all fail.
7. Raising `version` always comes with an AAD body: property test over random write sequences (body write, slot write, upgrade, rotate) checking that every state opens with the passphrase.

**Migration and rollback**
8. v1 fixture (`vault.slv.v1-backup` era) straight to v3: one backup named `v1`.
9. v2 fixture: one backup named `v2`, no `v1` file. A second write makes no new backup. Name collision gives `-<stamp>`.
10. Injected failure at each step of 7.1 (after backup, after commit, read-back failing): vault opens afterwards with the old or new form, never neither.
11. Concurrent upgrade from two processes: one wins, one gets `Changed`; vault valid.
12. A frozen copy of the current v2 parser returns `Error::Newer` on a v3 file.
13. Upgrade skipped (read-only folder): unlock still succeeds.

**Parameters and passphrase**
14. Header with 1 GiB memory or t=100 is refused before any KDF work (timed under 50 ms).
15. 11 characters rejected, 12 accepted; 12 multi-byte characters accepted (chars, not bytes); unlock with an old 8-character passphrase still works.
16. One `PRODUCTION` unwrap stays under a generous bound on CI (print the time, do not assert tight).

**Hello v2**
17. Round trip with pepper; wrong pepper fails; `None` pepper cannot open a v2 slot but opens a v1 slot.
18. v1 to v2 on use needs no second signature and keeps the challenge.
19. Known-answer test for `KEK_hello` with fixed signature, pepper, challenge, id, device.
20. `drive_copy` on a v3 file: no `hello`, `prf` and `extra` kept, still unlocks by passphrase.

**Body schema 3**
21. Round trip with `key` and `drive`; unknown `key.v` gives `Newer`.
22. `Debug` of `Entry`, `StoredKey`, `StoredDriveKey` contains no 16-char slice of the secrets; `serde_json::to_string(&summaries(..))` and `vault_items` contain none.
23. `token()` on both kinds gives `NotToken`; MCP `vault_token` refuses both.
24. `Item` JSON for both kinds has no secret field; `field_secret(name, "private_key")` and `"dmk"` return "no field".
25. Rotate keeps `key`, `drive`, `last_gen`; `prf` and `hello` cleared; new wraps use v2.
26. `set_last_gen` writes only when the value grows, and not when nothing changed (no revision churn).
27. Trashed drive key still found by the drive lookup; purge confirm path.

## 10. Implementation packages

| # | Package | Size | Model, effort |
|---|---|---|---|
| V1 | `crypto` AAD, header flags, `wrap_v`, parameter cap, passphrase rule | ~400 lines + tests | sonnet high |
| V2 | `upgrade_to_v3`, backup naming, read-back and restore, trigger changes | ~400 | sonnet high |
| V3 | Hello v2, pepper adapter, PRF AAD, upgrade on use | ~350 | sonnet high |
| V4 | Body schema 3, `Entry.key` / `Entry.drive`, categories, constructors, `drive_keys.rs` | ~500 | sonnet high |
| V5 | Tests 1-27, fixtures (v1, v2), GUI banner and spinner, docs | ~700 | sonnet medium; docs haiku low |
| R | Adversarial review of the lockout and migration paths (sections 3 and 7) | one pass | opus high |

Order: V1 -> V2 -> (V3, V4 in parallel) -> V5 -> R. The Opus review gates the merge, because this is a data-loss path.
