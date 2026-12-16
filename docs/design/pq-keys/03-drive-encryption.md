# 03. R1 encrypted drive sync (suite 1, `pq-sym-v1`)
Part of the pq-keys design set. See [README.md](README.md) for the overview, decisions D1..D8 and phase order.
Related: [01-phase0-consent.md](01-phase0-consent.md), [02-vault-v3.md](02-vault-v3.md), [04-key-import.md](04-key-import.md), [05-ai-key-use.md](05-ai-key-use.md).
Code references are to branch `build2` at 79364f3.

## 1. Summary
- Each drive gets one random 256-bit Drive Master Key (DMK).
- Everything SweepLoom writes for folder jobs is sealed with keys derived from it. That covers contents, names, folder structure, mtimes, index, journal and archive.
- The DMK lives in three places:
  - in the vault (the `Entry.drive` part, see [02-vault-v3.md](02-vault-v3.md));
  - as a DPAPI copy on each PC, so auto-sync works while the vault is locked;
  - optionally wrapped under a 256-bit recovery code in `seal.json` on the stick.
- Only symmetric primitives touch stick data. No public-key crypto at rest.
- Restore works on any PC with SweepLoom plus the vault passphrase (the stick's own vault copy is enough) or the recovery code. No mount driver in v1.

Decisions this doc assumes (the recommended option; see README.md):
- **D1:** symmetric DMK now. If the owner wants the write-only ML-KEM mode first, build suite 2 (section 11) before P5. The format already reserves it.
- **D2:** local DPAPI copy on by default, with the setting "Sync encrypted drives only while the vault is unlocked". If the owner says off, drop the DPAPI copy: sync waits for an unlocked vault. Stick-only protection is the same, but the never-expiring local key copy and its risk (section 10) disappear.
- **D3:** recovery code offered and encouraged, not forced, 256 bits. If forced, the setup checkbox becomes mandatory. If dropped, `seal.json.recovery` is always `null`.
- **D4:** vault header v3 ships first. This doc needs its per-slot AAD, the `DriveKey` category and the `hello[]` strip. Without D4 there is no safe place for the DMK.
- **D5:** restore through a session key needs the Phase 0 approval. If the owner picks a weaker D5, say so in the restore UI.

## 2. Where "post-quantum" is true, and where it stops
True: every operation that encrypts or authenticates stick data uses 256-bit symmetric primitives (XChaCha20-Poly1305, HKDF-SHA-256, HMAC-SHA-256). Shor does not apply. Grover gives about 128-bit security, the same reasoning NIST uses for AES-256 (category 5). There is no key exchange, so there is nothing to harvest now and decrypt later.

Not literally true, or not about quantum at all:
1. **The vault passphrase.** Argon2id (64 MiB, t=3 after D4) is memory-hard, but a weak passphrase is weak against everyone. It also opens the newest vault copy on the stick.
2. **DPAPI on domain-joined PCs.** The DPAPI master key is also encrypted to the domain's RSA backup key, which Shor breaks. This touches the local DMK copy and the session key. D2's setting avoids it.
3. **Hello slot v1** (RSA-2048). Fixed by Hello v2 and by never writing `hello[]` to a drive ([02-vault-v3.md](02-vault-v3.md)). Older vault copies already on a stick still carry it; section 4.3 covers them.
4. **Credentials stored in the vault** (P-256 passkeys, SSH keys) stay forgeable by a quantum attacker against their servers. We protect their storage only.
5. **Not a vault protection from a same-user process.** See the threat model (section 10).

## 3. Today (verified)
- Folder jobs copy plaintext: `copy.rs:91-111`; target mtime is set to the source mtime (`copy.rs:126`).
- The manifest is plaintext JSON and the journal is plaintext TSV (`manifest.rs:26-53`, `166-176`). Archive paths mirror source paths (`copy.rs:162-175`).
- The vault job branch is `plan.rs:44-46` and `run.rs:54-56`. It copies the vault file as is and dedupes by SHA of the bytes (`vault_job.rs:109-116`).
- `.git` is not in `DEFAULT_EXCLUDES` (`exclude.rs:11-19`), so repos on a plain stick are complete and usable by git today.
- `MarkerOnly` (marker equal, serial different) counts as sure and starts auto jobs (`state.rs:111-118`).
- The BitLocker warning card is `warning_card` in `ui_editor.rs:134-146`. The source-changed-mid-copy retry is `write_checked` in `copy.rs:73-88` (loops twice). `RelPath::is_safe` guards manifest paths (`manifest.rs:128`).
- `drive-sync.json` with an unknown version is renamed to `.bad` (`config_file.rs:42-43,60`).
- The CLI does not depend on `sweeploom-drivesync` today. Dispatch is at `crates/sweeploom-cli/src/lib.rs:103` (verify line when starting P6).

## 4. UX
### 4.1 Encryption card (drive editor, `ui_editor.rs`)
For an encrypted drive the BitLocker card is replaced by an **Encryption** card.
- **Off:** "Files copied to this drive can be read by anyone who has it." Button **[Encrypt this drive...]**.
- **Vault locked:** "Unlock the vault first. The drive's key is kept in your vault." **On:** "Encrypted. Key in your vault. Recovery code set." Link "Show recovery code" (needs the vault; Hello or passphrase re-entry per D5/D6 rules).
- The Conflicts control is hidden. Nobody can edit ciphertext usefully. A changed or damaged object is rewritten from the PC copy, and the old one goes to the archive.
- Setting: "Sync encrypted drives only while the vault is unlocked" (D2).

### 4.2 Setup dialog
> **Encrypt this drive.** SweepLoom will encrypt every file it copies here, including names and folders. To read them on another PC you need SweepLoom and your vault passphrase, or this recovery code:
> `XXXXXX-XXXXXX-...` (54 characters, 9 groups of 6) [Copy] [Save as text...]
> Warning: the code plus the drive gives access to everything. Keep them apart.
> Checkbox: I saved the recovery code somewhere other than this drive. [Encrypt] [Cancel]

The code is optional (D3): "Skip" leaves `recovery: null`. It can be created, and shown again, later after unlocking the vault.

### 4.3 Encrypting an existing plain drive, and leftover plaintext
Order: vault unlocked, create DMK and the drive key, write DPAPI copy, write `seal.json`, set config, first sealed run (previewed as `FirstSealed`, "First encrypted copy: 1,204 files, 2.1 GB"). The space check counts the plaintext that is still there.

After the first successful sealed run, prompt (never auto-delete):
> This drive still has unencrypted copies in "SweepLoom Sync\Projects". Remove them? Deleted files can sometimes be recovered from flash drives. If they were private, a new drive is the safest choice.
> [Remove unencrypted copies] [Keep for now]

Targets: the old plaintext `<root_dir>\<target>`, `.sweeploom-sync\jobs\<id>`, and plaintext archive stamps. Old vault copies carrying `hello[]` are rewritten stripped (Phase 0, [01-phase0-consent.md](01-phase0-consent.md) section 3.3), then the card offers "Rotate vault key" (it clears the PRF and Hello slots, `items_rekey.rs:205-206`, so say so).

### 4.4 Other states
- **New PC, no local key:** "Waiting for the vault. Unlock it once on this PC so SweepLoom can use this drive's key."
- **Possible clone** (serial differs or MAC fails): "This drive looks like a copy of 'Blue stick'. Use it as 'Blue stick'?" [Use it] [Not this drive]
- **Damaged objects:** "12 files on the drive failed their check. They will be written again; the damaged copies went to the archive."
- **Key mismatch:** "This drive was encrypted with a different key. Nothing was changed." **Rollback:** "The drive's sync record is older than the one your vault knows about. Was the drive restored from an old copy?"

## 5. On-stick layout and formats
All integers are little-endian unless noted.
```
<vol>\.sweeploom-sync\drive.json        unchanged plaintext marker
<vol>\.sweeploom-sync\seal.json         NEW: key_id, recovery wrap, MAC
<vol>\.sweeploom-sync\vault\            unchanged names; hello[] stripped
<vol>\<root_dir>\Encrypted\READ ME.txt  what this is, where to get the CLI, link to the spec
<vol>\<root_dir>\Encrypted\<job_id>\index.slx
<vol>\<root_dir>\Encrypted\<job_id>\journal.slx
<vol>\<root_dir>\Encrypted\<job_id>\o\<id[0..2]>\<id>.slo
<vol>\<root_dir>\Encrypted\<job_id>\archive\<stamp>\<id[0..2]>\<id>.slo
```
- `job_id` is the existing random `j-xxxxxxxx`. The user's folder name is never written.
- Each job folder plus `seal.json` plus one vault copy (or the recovery code) is enough to restore. No `.exe` on the stick: it could be swapped. README only.

### 5.1 `seal.json` (v1)
```json
{ "format": "sweeploom-drive-seal", "version": 1, "suite": 1,
  "marker": "<uuid = drive.json marker>", "key_id": "<32 hex>", "vault_id": "<16 hex>",
  "created_ms": 0, "volume_serial": 305419896,
  "recovery": { "nonce": "<48 hex>", "wrapped": "<96 hex>" },
  "mac": "<64 hex>" }
```
- `key_id` = HMAC-SHA-256(DMK, "sweeploom/drive/v1/key-id")[0..16]. 16 bytes, so it also commits to the key (128-bit). `recovery` may be `null`.
- `mac` = HMAC-SHA-256(K_marker, "sweeploom/drive/v1/seal\0" ‖ lp(marker 16 B) ‖ key_id ‖ lp(vault_id) ‖ u8 suite ‖ u64 created_ms ‖ u32 volume_serial ‖ lp(recovery bytes or empty)), with lp(x) = u32 length ‖ x. It covers binary fields, never JSON text.
- Strict parser: 16 KiB cap, fixed field set, unknown `version` refused.

### 5.2 Object `.slo` (one per source file)
```
off len field
0   4   magic "SLO\x01"
4   1   suite = 1
5   1   chunk_shift = 16        (64 KiB chunks)
6   1   flags (bit0 = padded files, reserved; 0 in v1)
7   1   reserved = 0
8   16  key_id
24  32  file_salt (fresh random per object write)
56  4   meta_len (ciphertext length, max 65,552)
        --- H = bytes[0..60] ---
60  ..  meta_ct = XChaCha20-Poly1305(K_obj, nonce 0x01 ‖ 0^23, AAD=H, pad_to_256(meta_json))
..      data = STREAM-BE32<XChaCha20-Poly1305>(K_obj, nonce_prefix 0x02 ‖ 0^18 (19 B), AAD=H)
        64 KiB plaintext per chunk; last-flag on the chunk reaching EOF;
        an empty file is one empty final chunk
```
- `meta_json` = `{"v":1,"job":"j-..","obj":"<id>","path":"src/Main.rs","size":N,"mtime_ns":T,"gen":G,"sha256":"..."|null}`, zero-padded to a multiple of 256 bytes so meta length does not leak path length.
- Meta and data are kept apart by the first nonce byte (0x01, 0x02), on top of using the same key only for one object. The key is unique per object because `file_salt` is fresh.
- The object mtime on the stick is the write time. The source mtime is never written there.
- The reader requires `meta.job`, `meta.obj` and the file name to match, and `size` to equal the decrypted length. Overhead: 60 B header, about 256 B meta, 16 B per 64 KiB.

### 5.3 Index `.slx` (replaces `manifest.json`)
```
0  4  magic "SLX\x01" | 4 1 kind=1 | 5 3 reserved | 8 16 key_id | 24 8 generation u64
32 24 nonce (random) | 56 .. XChaCha20-Poly1305(K_index(j), nonce, AAD = bytes[0..32] ‖ job_id, json)
```
JSON: `{version, job, job_name, generation, complete, run, mirrored, rebuilt, files:{<casefolded key>:{path, obj, src:[size,mtime_ns], dst:[size,mtime_ns], commit, ct_len, sha256?}}, archive:[{stamp, path, obj, src, commit, ct_len}]}`.
- `commit` = SHA-256(H)[0..16] of the object header, `ct_len` = object byte length. **Restore requires both to match.** This stops swapping in an archived copy of the same object, or an object from an older image of the stick (the archived object decrypts cleanly otherwise, because `file_salt` is in its own header).
- Saves are atomic: part file, `sync_all`, rename (same as `manifest.rs:135-145`). Max size 256 MiB.
- Rollback: the generation high-water mark per job is kept in PC-local state **and** in the vault drive key (`last_gen`, raised by the engine in one vault write at the end of a run when the vault is unlocked and the value grew). A lower generation on the stick raises the rollback warning. Restore shows the generation and "last synced" date.

### 5.4 Journal `.slx` (kind=2)
- Header: magic "SLX\x01", kind=2, key_id (16), base_gen u64, salt16.
- Frames: u32 ct_len ‖ nonce24 ‖ ct. AAD = header ‖ u64 frame_index. One entry per placed file: `{key, path, obj, src, dst, commit, ct_len}`.
- A torn last frame is ignored (as `manifest.rs:178-201`). A bad middle frame stops the merge and rebuilds the index, with a warning.

### 5.5 Object id
`obj_id` = base32 (lowercase, no padding) of HMAC-SHA-256(K_name(j), casefold(rel))[0..20], 32 characters. Casefold uses `fold::Keyer`. The same path gives the same id, so an update replaces in place. A case-only rename is an index-only update.

## 6. Crypto spec (suite 1)
Primitives (all already in `Cargo.lock` except `hkdf`): `chacha20poly1305` 0.10.1 with feature `stream` (aead 0.5.2 STREAM-BE32), `hkdf` 0.12.x on `sha2` 0.10.9 / `hmac` 0.12.1, `rand` 0.8 `OsRng`. Stay on the rand_core 0.6 generation. No PQ crates. Verify before use: hkdf 0.12.4 is the latest on hmac 0.12 / sha2 0.10.
```
DMK      = 32 B from OsRng
key_id   = HMAC(DMK, "sweeploom/drive/v1/key-id")[0..16]
PRK      = HKDF-Extract(salt = "sweeploom-drive-v1", ikm = DMK)
K_marker = Expand(PRK, "marker", 32)
K_name(j)    = Expand(PRK, "names\0"   ‖ job_id, 32)
K_index(j)   = Expand(PRK, "index\0"   ‖ job_id, 32)
K_journal(j) = Expand(PRK, "journal\0" ‖ job_id, 32)
K_obj    = HKDF(salt = file_salt, ikm = DMK, info = "object\0" ‖ job_id ‖ "\0" ‖ obj_id ‖ "\0" ‖ u8 suite)
Recovery code: 256 random bits, Crockford base32, 52 chars + 2 check chars.
   normalize: uppercase, I/L -> 1, O -> 0, drop separators; reject on bad check.
   KEK_rec = HKDF(salt = "sweeploom-drive-v1", ikm = code bytes, info = "sweeploom/drive/v1/recovery", 32)
   (no Argon2: the code already has 256 bits of entropy)
   wrapped = XChaCha20-Poly1305(KEK_rec, random 24 B nonce, AAD = "sweeploom/drive/v1/recovery\0" ‖ marker ‖ key_id, DMK)
Local copy: CryptProtectData(DMK, entropy = "sweeploom drive key v1" ‖ marker, UI_FORBIDDEN),
   user scope, never LOCAL_MACHINE.
   Path: %LOCALAPPDATA%\sweeploom\drive-keys\<marker>.key  {version, marker, key_id, sealed}
   Goes through the existing SessionSeal-style adapter (seal.rs). Off Windows: no local copy in v1.
```
Rules that make it safe:
- **`file_salt` is created inside `ObjectWriter::new()` and is never accepted from the caller.** Fixed nonces are only safe because the per-object key is unique. The retry at `copy.rs:73-88` must therefore create a new `ObjectWriter` (new salt) per attempt. A test asserts a different salt per attempt.
- The header `H` is in the AAD of every chunk. STREAM counter and last flag catch truncation and reordering. `job_id` and `obj_id` are in `K_obj`, so moving a file to another path or job fails.
- Index and journal use random 24 B nonces. The only unauthenticated parsing is `drive.json` and `seal.json`; everything else is authenticated before any JSON is parsed.
- Verify mode: read the part file back and check every tag. SHA-256 of the plaintext goes into meta only when `verify` is on.
- Not preventable offline: rolling back the whole job folder to an older consistent state. Only the PC and vault high-water mark can warn.

## 7. Engine changes (`crates/sweeploom-drivesync`)
### 7.1 Placement
A sealed path beside the vault-job branch, same pattern:
- `plan.rs:44-46` and `run.rs:54-56`: add `if drive_sealed && job.source == Source::Folder { sealed::plan(...) / sealed::run(...) }` before the plaintext path.
- Reuse: `walk.rs`, `fold::Keyer`, `clock::same_mtime`, `names::part_name`, the `TargetFs` trait (`fs.rs:38-77`), and the `Action`, `Plan`, `Totals` types. The GUI preview and report stay unchanged.
- `SyncError` (`lib.rs:78-110`) gains `KeyMissing`, `KeyMismatch`, `Tampered(String)`. The exhaustive `message()` in `worker_run.rs:173-188` must follow.
- `TooLargeForFs` (`walk.rs:186`) and the free-space check (`review.rs:81`) use the sealed size.

### 7.2 Never fall back to plaintext
- The key comes from the vault or the DPAPI copy, never from the stick. With neither, the run is skipped ("Waiting for the vault").
- Guard in both directions, before any write:
  - the stick has `seal.json` but the config says not encrypted: stop, "This drive is encrypted, but the settings on this PC say it is not. Nothing was changed.";
  - the config says encrypted but the stick has no `seal.json`, or its `key_id` differs: stop (`KeyMismatch`).
- An older build renames `drive-sync.json` v2 to `.bad` and runs no jobs (fails closed). The new build restores a v2 `.bad` it finds.

### 7.3 `ObjectWriter` and `ObjectReader` (`seal_stream.rs`)
- `ObjectWriter::new(dmk_view, job, obj_id, meta)` owns `file_salt`. No setter, no parameter. Reader and writer are `Read` / `Write` adapters over STREAM, 64 KiB chunks.
- The in-memory DMK type is a zeroizing `[u8; 32]` with no byte output in `Debug`.

### 7.4 Plan
Inputs: source walk, authenticated index, stat of each referenced object.
- No index entry: `Copy`. Source changed and object stat equals `dst`: `Update` (old object to archive).
- Object missing or stat differs from `dst`: authenticate it. Valid and `commit`/`ct_len` match and meta `src` equals source: adopt. Otherwise `Update` with the warning "failed its check; written again".
- Mirror: entries whose source is gone: `Delete` (object moves into `archive\<stamp>\`).
- Unknown files in the job folder are ignored, never parsed. First run: new `ReviewReason::FirstSealed`.

### 7.5 Run
- Per file: stream source through STREAM into `o\ab\.<id>.slo.sweeploom-part`, `sync_all`, optional read-back, rename (or `replace_with_backup` to the archive). One journal frame per placed file. Save the index at the end, then drop the journal.
- Leftover part files are deleted, never adopted (port from `target.rs`; verify). Yank safety stays as today: part, `sync_all`, one rename.

## 8. Restore
### 8.1 CLI (`cmd_drive*.rs`, P6)
```
sweeploom drive info    <E:>                 # no key: sealed?, marker, newest vault copy, job count
sweeploom drive list    <E:> [--job NAME] [--at STAMP]
sweeploom drive verify  <E:> [--job NAME]    # decrypt-check every object, write nothing
sweeploom drive restore <E:> --to DIR [--job NAME] [--path GLOB]... [--at STAMP] [--overwrite]
Key source (first that works): --recovery (prompt) | --vault FILE (passphrase prompt;
   default: newest verified copy in <E:>\.sweeploom-sync\vault) | the unlocked vault session
```
- The CLI never uses the DPAPI copy. That copy is for GUI unattended sync only.
- **Session key source needs approval.** A restore that takes the key from an unlocked session goes through the fixed Phase 0 approval ([01-phase0-consent.md](01-phase0-consent.md)). An agent cannot run it alone. Passphrase and recovery-code prompts need a real terminal; the `SWEEPLOOM_VAULT_PASSPHRASE` variable is ignored here.
- Refuses a destination on the stick itself, and a non-empty destination without `--overwrite`. Writes through part files, checks every chunk before the rename, uses `\\?\` long paths.

### 8.2 Path safety (every restore, CLI and GUI)
The index and meta are authenticated, but a PC that holds the DPAPI copy can write a hostile index. So:
- apply `RelPath::is_safe` (`manifest.rs:128`) to every path;
- also refuse Windows reserved names (CON, NUL, COM1...), alternate data streams (`:`), trailing dot or space, and `\\?\` or drive prefixes in the stored path;
- never follow reparse points (symlinks, junctions) in the destination;
- after canonicalisation, the final path must be inside the destination;
- a failing file is reported ("src/a.rs failed its check and was not restored") and the rest continues.

### 8.3 GUI restore screen (P7)
Also shown for an unknown drive that has `seal.json`.
> **Restore from drive.** Blue stick (E:). Encrypted by SweepLoom. Last synced Dec 14, 18:02 (generation 42).
> Unlock with: (o) My vault ( ) Vault copy on this drive (passphrase) ( ) Recovery code
> Folder: [myrepo] Version: [Newest / archive stamps]. Restore to: [folder...] [Restore]

Result: "Restored 1,204 files (2.1 GB). 0 failed." Using the session key from the GUI is a person acting in the GUI, so no extra card. The rollback warning from section 5.3 is shown before the restore starts.

## 9. GitHub repo use case
- An encrypted repo on the stick cannot be used by `git clone E:\...` any more (it can on a plain drive today).
- v1 is restore-only: `sweeploom drive restore E: --job myrepo --to C:\src\myrepo` gives a byte-identical working copy with `.git` and the original mtimes, so `git status` is clean. `--path "src/**"` restores part of it.
- `.env` and other secrets are encrypted on the stick. The stick is a sealed backup and transport, not a working directory.
- A git-bundle job (`git bundle create --all`, restore with `git clone repo.bundle`) is a later package (Phase 4). Not in P1-P7.
- Vault pins (`snap.rs`) are not an alternative: 4 MiB per file, 2,000 files, 32 MiB total (`snap_tree.rs:11-13`), `.git` excluded.

## 10. Threat model
| Attacker | Can | Cannot |
|---|---|---|
| **Stick only** (now or with a quantum computer) | See it is a SweepLoom drive; marker, label, `seal.json`; job count; object count, ciphertext sizes (plaintext size within about 256 B), write times, archive stamps; vault copy headers. Guess the vault passphrase offline against the newest vault copy. Delete, corrupt or roll the stick back. | Read any content, name, folder or mtime. Change or swap an object without detection (`commit`, `ct_len`, STREAM). Get help from Shor. |
| **Stick + passphrase** | Everything, including every vault item in the copies. Old vault copies open with old passphrases. | By design: restore works anywhere. After a passphrase change, prompt to delete older vault copies and offer a re-key. |
| **Copy of the PC disk** | Read plain sources unless BitLocker. Crack the Windows password and open the DPAPI DMK copy and session key. On a domain, via the domain backup key. | Read the stick without DPAPI or the passphrase. Advice: BitLocker with TPM+PIN. Setting from D2 removes the DMK copy. |
| **Same-user agent or malware** | Call CryptUnprotectData on the DMK copy and session key, read the stick and sources, edit `drive-sync.json`. No OS boundary exists between same-user processes. | Get the DMK through SweepLoom's surfaces: no drive tool in MCP; `vault_token` refuses `drive_key` items (`store.rs:264-276`, add a test); CLI restore with a session needs Phase 0 approval. This is a policy boundary, not a crypto boundary. |
| **Quantum computer** (plus any above) | Break Hello v1 slots (PC only after this change), domain DPAPI backup, passkey and SSH signatures as credentials. | Break stick data, index, names, vault body or wraps, recovery slot. |
| **Hostile host PC writing the stick** | Plant files, damage objects, replace `seal.json`. | Make SweepLoom write plaintext (key never comes from the stick, `key_id` guard). Get unauthenticated data parsed beyond strict `seal.json`. |

Honest limits:
- The GUI persists the DPAPI-sealed session DEK (`vault_api_real.rs:48`). Whoever can unseal DPAPI gets the vault, the DMK and everything. The DMK copy sits under the same protection and, unlike the session, **never expires**. This is why D2 has a setting.
- A sector-level clone copies the serial and the MAC. No file on a dumb USB stick prevents that. Encryption is what makes a clone useless.
- File count and sizes are visible. Padding of file sizes is reserved (`flags.bit0`), off in v1. Marker binding: `seal.json.mac` is verified with the DPAPI key even while the vault is locked. For encrypted drives, a serial mismatch, bad MAC or missing local key gives `NeedsConfirm`, not auto-sync. For plain drives `MarkerOnly` also becomes `NeedsConfirm` (Phase 0, `state.rs:111-118`).

## 11. Suite 2 (reserved, not built here)
`suite = 2` is `pq-xwing-wo-v1`: write-only mode with ML-KEM-768 + X25519 (X-Wing). A PC would pin only a public key, encapsulate once per run to an epoch key, and never hold anything that decrypts the stick's history.
- Why it is later (review score 7 vs 8 for security gain, 4 vs 8 for data-loss risk):
  - Its extra benefit is narrow. The session DEK and DMK copy sit under the same DPAPI, and the PC already holds the plain sources. It only protects archived and deleted versions after the session has expired.
  - The PC cannot check at write time that its output is decryptable. A bug would give silent, unrecoverable backups.
  - It needs a PC cache as the source of truth, per-writer heads and "prune only your own epochs" rules to avoid forks and data loss.
  - Its crates (`x-wing`, `ml-kem` 0.3) are pre-release, the X-Wing spec is an IETF draft, and they may bring a third `rand_core` major. Not in `Cargo.lock`: ml-kem, x-wing, x25519-dalek, sha3.
- What this doc keeps for it: the `suite` byte, the `key_id` field, the H header, padding and a `kem` slot.
- Build it only if "laptop and stick stolen together" becomes the priority (D1).

## 12. File-level change list
**crates/sweeploom-drivesync** (each new file under 300 lines)
- Edit `Cargo.toml` (hkdf, chacha20poly1305 `stream`), `lib.rs` (modules, `SyncError` variants), `config.rs` (`DriveConfig.encryption: Option<DriveSeal>`, serde default; version 2 only when a drive is encrypted), `config_check.rs` and `config_file.rs` (accept 1 and 2, `.bad` recovery; `config.rs:12`, `config_check.rs:131-134`), `plan.rs:44-46`, `run.rs:54-56`, `report.rs` (`RunHooks.prepare_vault`, vault copy transform from [01-phase0-consent.md](01-phase0-consent.md)), `vault_job.rs:106-116` (transform before the SHA dedupe), `types.rs` (`ReviewReason::FirstSealed`).
- New: `seal_keys.rs`, `seal_stream.rs`, `seal_file.rs`, `seal_index.rs`, `seal_journal.rs`, `sealed_plan.rs`, `sealed_run.rs`, `sealed_restore.rs`; tests `tests_sealed_basic.rs`, `_tamper.rs`, `_yank.rs`, `_kat.rs`, `_restore.rs`, with `testdata/seal_kat_v1.json`.

**crates/sweeploom-vault** (detail in [02-vault-v3.md](02-vault-v3.md)): new `drive_keys.rs` (`put_drive_key`, `drive_key`, `drive_keys_of_copy(bytes, passphrase)` read-only, `set_last_gen`; the `Entry.drive` part `{dmk, recovery_code, marker, key_id, last_gen per job}` sits outside `Item`); edit `store.rs` (`kind_name`, `token` refuses it), `items.rs` (`Category::DriveKey`).

**crates/sweeploom-cli**: add the drivesync dependency; `lib.rs:~103` `"drive" => cmd_drive::run`; new `cmd_drive.rs`, `cmd_drive_restore.rs`, `cmd_drive_key.rs`; test in `mcp_vault_tests.rs` that `drive_key` is refused.

**apps/sweeploom-gui/src/drives**: edit `ui_editor.rs` (Encryption card, hide Conflicts), `worker_run.rs:157-188` (key lookup, sealed path, messages), `state.rs:101-122` and `guard_ident.rs` (MAC check, `NeedsConfirm`), `worker_volumes.rs` (write `seal.json`), `fake.rs`. New: `keys.rs` (DPAPI copy, generation state), `ui_seal.rs`, `ui_restore.rs`, `restore_flow.rs`, `tests_seal.rs`.

**docs**: new `docs/DRIVE-ENCRYPTION.md` (format spec, test vectors, threat model, section 2 of this doc); edit `docs/SAFETY.md`, `docs/CLI.md`, `docs/FAQ.md` ("Can I use git on the encrypted stick?").

## 13. Tests
- **KATs:** fixed DMK, salt and paths give fixed bytes for `key_id`, `obj_id`, `.slo` at 0, 1, 65,535, 65,536, 65,537 and 200,000 bytes, the index and `seal.json`. Published in the docs for third-party decryptors. Optional Python reference decryptor.
- **Tamper (each fails closed):** flip any byte (property test); truncate at and inside a chunk; swap two chunks; drop the last chunk; copy an object to another id or job; **replace an object with its archived older copy (`commit`/`ct_len` mismatch)**; change `key_id` or `chunk_shift`; wrong DMK; `meta_len` overflow.
- **Nonce safety:** two `ObjectWriter`s for the same file get different `file_salt`; the source-changed retry gets a new salt each attempt. **Journal:** torn last frame ignored; bad middle frame rebuilds with a warning; reordered frames rejected.
- **Leak:** after a sealed run, scan every byte on the volume for sentinel file names, folder names, job names and content strings: none. Object mtimes differ from source mtimes.
- **Never plaintext:** config says encrypted but no `seal.json`; `key_id` mismatch; `seal.json` present but config plain. Each stops with no write. Run with no key: skipped.
- **Engine parity:** port `tests_basic`, `tests_yank` (yank between part and rename, between object and index), `tests_flaky`, mirror and archive, case-only rename, source change mid-copy, FAT32 size limit on sealed size.
- **Restore:** path safety (`..`, `CON`, `a:b`, trailing dot, `\\?\`, reparse point, outside-destination), `--path`, `--at`, destination on stick refused, damaged object reported and skipped, rollback warning, session key source without approval is refused.
- **Identity:** `state.rs` matrix, MAC valid/invalid/unknown by serial equal/different. **GUI shots (fake data):** Encryption card, recovery dialog, restore screen, clone prompt.

## 14. Packages
| # | Package | Size | Model / effort |
|---|---|---|---|
| P1 | Crypto core: keys, STREAM object format, `seal.json`, recovery code, base32, KATs. Needs no vault work. | ~900 lines | sonnet high; opus high review of the format |
| P2 | Sealed index and journal, with tests | ~500 | sonnet medium |
| P3 | Sealed plan, run and restore engine; parity, yank and leak tests | ~1,300 | sonnet high; opus high review (data loss, yank) |
| P4 | `DriveKey` API on vault v3 ([02-vault-v3.md](02-vault-v3.md)); `prepare_vault` hook | ~400 | sonnet high |
| P5 | GUI: Encryption card and dialog, DPAPI key store, worker path, MAC identity, plaintext cleanup prompt, shots | ~1,100 | sonnet medium |
| P6 | CLI `drive info/list/verify/restore`, key sources, Phase 0 approval for session restore | ~600 | sonnet medium |
| P7 | GUI restore screen | ~500 | sonnet medium |

Order (phase 2b in README.md): P1, P2, P3 (needs no vault); then P4 (needs Phase 1), P5, P6; then P7. Docs by haiku low. P1-P3 never touch plain drives. Phase 4 follow-ups: suite 2, git-bundle job.
Before coding, also confirm: `chacha20poly1305`'s `stream` feature pulls nothing new; `target.rs` leftover-part handling; the CLI dispatch line `lib.rs:103`; how `SessionSeal` (`seal.rs:8-16`) can be reused for per-drive DPAPI entropy.
