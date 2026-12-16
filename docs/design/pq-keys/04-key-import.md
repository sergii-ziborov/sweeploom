# R2: Key import by drag and drop

Part of the pq-keys design set. See [README.md](README.md) for the overview, decisions D1..D8 and phases. Related: [01-phase0-consent.md](01-phase0-consent.md), [02-vault-v3.md](02-vault-v3.md), [03-drive-encryption.md](03-drive-encryption.md), [05-ai-key-use.md](05-ai-key-use.md).

A person drags a key file onto SweepLoom. After a confirm sheet it goes into the vault as an `SshKey` entry. Code references were read on branch build2 at 79364f3.

## 1. Goals and non-goals

**Goals**
- Drop one or more files, or a folder such as `.ssh`, on **any** screen. Confirm sheet shows name, type, fingerprint, status.
- Formats: OpenSSH (Ed25519, RSA, ECDSA P-256/384/521, `sk-*` handles), RSA PKCS#1 (AWS EC2 `.pem`), PKCS#8 plain and encrypted, SEC1, PuTTY `.ppk` v2/v3 plain or encrypted. `.pub` and `-cert.pub` only supply a comment or a certificate.
- Duplicates found by public-key fingerprint, whatever the file format.
- The person decides what happens to the original file. Default: keep.
- Show and Copy of the private key only in the GUI, behind Hello or passphrase (D6).
- CLI `sweeploom vault add-key` and `key-pub`. Optional AWS access-key CSV (K8).
- The private key lives where `field_secret` and `vault_token` can never return it. R3 signs from it later.

**Non-goals (v1)**
- Key generation, writing `.ppk`, X.509 and `.pfx`, DSA, OpenSSL traditional encrypted PEM (`Proc-Type: 4,ENCRYPTED`; refused with a conversion hint), secure wipe, any CLI or MCP private-key export, post-quantum SSH keys (`mldsa44-ed25519` is a later R3 item).

## 2. Decisions

Owner decisions are D1..D8 in [README.md](README.md). This doc assumes the recommended option of each:

| ID | This doc assumes | If the owner picks otherwise |
|---|---|---|
| D4 | Vault v3 ships, so schema 3 carries `key` (see 02) | No v3: R2 needs its own conditional schema bump. Not designed. |
| D5 | CLI `approve` needs Hello or a terminal passphrase | Only affects R3 use; import itself is unchanged. |
| D6 | Show/Copy in the GUI only, behind Hello or passphrase re-entry. No CLI or MCP export. | If a plain confirm is chosen, UI Automation (eframe builds with accesskit) can click through it. R3 protection is void. |
| D8 | No `credential_process` with long-term keys, so the K8 AWS access-key CSV (a settled default, not a decision) ships with R2 as Token items | Drop K8 only if the owner wants no AWS key handling. A dropped `accessKeys.csv` then needs a refusal toast instead of a broken login import. |

Settled defaults (not owner decisions): keep the key decrypted inside the vault (import strips the key's own passphrase, which R3 needs); no original file bytes stored; category `ssh_key` shown as "SSH key"; drop on any screen; folder drop top level only; original file: prompt, never auto-delete.

## 3. How it fits the existing code

| Fact | Where | Consequence |
|---|---|---|
| Body is `Entry { item, passkey }`; a passkey's private key sits outside `Item`. | `body_v2.rs:16-20`, `body_wire.rs:28-33`, `store.rs:187-205` | Add `Entry.key: Option<StoredKey>`. `item()`, `field_secret()` and `vault_token` (`mcp_vault.rs:97-128`) never see it. |
| Field ids `[a-z0-9_]`, values capped at 4 KiB. | `items_save.rs:14-19,132-137,181-188` | RSA-8192 is about 6.5 KB. It would not fit a field. `StoredKey` has no such cap. |
| Update keeps passkey fields; category cannot change; new passkey refused. | `items_save.rs:44-48,84-90`, `vault_edit_pane.rs:19-25` | Same rules for keys. "+ New > SSH key" opens the add-from-file dialog. |
| Summary copies all Text fields into `non_secret`. | `items_view.rs:45-50` | Type, fingerprint, public key are Text fields. Safe. The private key is not a field. |
| Exhaustive `Category` matches. | `store.rs:243-253`, `vault_parts.rs:134-142,165-200`, `vault_edit.rs:60-88` | Update all. `CATEGORIES` becomes `[Category; 9]` (`SshKey` here, `DriveKey` from [03](03-drive-encryption.md); see 02 section 6.1). |
| Only drop handler is CSV import, Vault screen, unlocked. | `vault_import_ui.rs:16-25`, `vault.rs:128-130` | Replace with one router running every frame. |
| `VaultScreen::tick` runs on every screen. | `app.rs:218-219`, `screens/mod.rs:81` | Router is a `VaultScreen` method called from `app.rs`. |
| `prepare_trash` refuses outside-home, `.ssh`, names with `secret/credential/auth/token`. | `sweeploom-exec/src/manual_trash.rs:29-108` | `~/.ssh/id_rsa` cannot be trashed today. A narrow helper is needed (section 7). |
| Passphrase env var is a local override. | `cmd_vault.rs:145-155` | Same pattern for `SWEEPLOOM_KEY_PASSPHRASE`, with the risk in section 10. |
| Secrets on screen drive capture exclusion. | `vault_state.rs:207-215` | The reveal window must count. |

**Schema and backup.** Body schema 3 and header v3 come from [02-vault-v3.md](02-vault-v3.md). One bump carries both `Entry.key` and `Entry.drive` ([03](03-drive-encryption.md)). R2 adds no schema constant of its own and no "back to schema 2 after the last key is purged" path. Backup naming uses the generalised `backup(folder, "v2")` from 02. The "vault now holds SSH keys, older builds cannot open it" banner is shown by 02 on the v3 migration, not by R2.

## 4. Crates (versions to verify before implementing)

Not in `Cargo.lock` today: ssh-key, ssh-encoding, rsa, pkcs1, p384, p521, ed25519-dalek, bcrypt-pbkdf, pem-rfc7468. Already there: p256 0.14.0, pkcs8 0.11.0, sec1 0.8.1, signature 3.0.0, sha2 0.10.9 and 0.11.3, sha1 0.10.7, zeroize 1.9.1, argon2 0.5.3.

```toml
ssh-key = { version = "0.7.0", default-features = false, features = ["std","alloc","sha2","crypto","encryption","ppk"] }
rsa = { version = "0.10.0", features = ["pkcs5"] }
pkcs8 = { version = "0.11", features = ["pem","encryption"] }   # verify
pkcs1 = { version = "0.8", features = ["pem"] }                  # verify version rsa 0.10 uses
ed25519-dalek = { version = "3", features = ["pkcs8"] }          # verify
p384 = { version = "0.14", features = ["pkcs8"] }  p521 = { version = "0.14", features = ["pkcs8"] }
```
Verify:
- ssh-key 0.7.0 exists (R2 draft says 2026-12-05) and has features `ppk`, `encryption`, `crypto`. It should pull argon2 0.6 beside 0.5.3, sha2 0.11 and rand_core 0.10. Fallback 0.6.7 brings p256 0.13 and rsa 0.9 (Marvin timing flaw), so avoid it.
- rsa 0.10.0: RUSTSEC-2023-0071 status (the OSV scan from 79364f3 will flag it). Import does no RSA private operation; R3 signing will. Also whether PEM needs the `pem` features above.
- `dsa` and `tdes` stay off. The `ppk` and Argon2 limits (`MAX_ARGON2_*`) in ssh-key.
- tokio is banned (`deny.toml:14`). None of the above uses it.

## 5. UX

### 5.1 Dropping files (any screen)
- **Hover:** while `raw.hovered_files` is not empty, paint a foreground overlay: "Drop to add to your vault". Caption: "SSH and AWS key files go into the encrypted vault. Password CSV files open the import."
- **Drop:** take paths only. Sniff by content (section 6.1). Then:
  - Nothing usable: toast "No key files in what you dropped."
  - CSV: existing CSV import, now on any screen.
  - Keys: go to Vault > Items (`app.nav = Nav::Vault; app.vault_view = VaultView::Items`), start `Job::KeyRead`.
- **Folder:** top level only, stop enumerating at **200 entries** (do not list the whole folder first). Skip `known_hosts*`, `config`, `authorized_keys`. Pair `X` with `X.pub` and `X-cert.pub`.
- **Elevated app:** Windows blocks Explorer drag. "Add key file..." (in "+ New" and on the empty card) opens a path box like the CSV dialog (`vault_import_ui.rs:40-76`).

### 5.2 Locked or missing vault
- Locked: keep paths in `keys.pending`. **Read no bytes while locked.** The unlock card shows "Unlock the vault to add 2 key files." and [Don't add]. After `Done::Opened` (`vault_apply.rs:28-31`) queue `Job::KeyRead`. Pending expires after 10 minutes, on Lock, or on cancel.
- No vault: first-run card says "Create a vault to store 2 key files." Same queue.

### 5.3 Confirm sheet (`egui::Modal`, 720 px, like `vault_import_ui.rs:78-137`)
Title "Add 2 keys to the vault". Columns: Title (editable; default is the comment, else file name without extension), Type, Fingerprint, Status.
- **Fingerprints:** two lines per row. `SHA256:` (matches `ssh-keygen -lf`) and, for RSA, the AWS-style colon hex (section 6.3). Shortened in the middle, full value on hover.
- **Status pills:** New (Ok); Already in the vault as "x", skipped (Muted); In the trash as "x", restore it (Caution; restores, adds nothing); Weak, e.g. "RSA 1024, added anyway" (Caution); `sk-*` "Needs the security key to sign" (Caution); Skipped with reason (Warn).
- **Tags box:** default `ssh`, plus `aws` for `.pem`/`.ppk` names or empty-comment PKCS#1.
- **Original files prompt** (never auto-delete). Radio: (default) "Keep the files where they are" / "Move them to the Recycle Bin after adding". Caption: "The Recycle Bin keeps a readable copy until you empty it. Backups, OneDrive and restore points may hold copies too. SSDs cannot be wiped reliably, so SweepLoom does not offer secure delete." Files in `~/.ssh` add: "ssh and Git read these files directly. If you remove them, those tools stop working until SweepLoom's SSH agent exists (R3)." Files outside home, on removable or network drives: radio disabled, "Delete it yourself."
- Buttons: [Cancel] [Add N keys] (N = New rows). The sheet holds only public data, so it does not count as a secret on screen. Parsed keys are dropped on Cancel or Lock.

### 5.4 Passphrase sheet (one file at a time)
"old-box.pem is protected by a passphrase." Caption: "SweepLoom opens the key once and stores it in the vault. The key's own passphrase is not kept." [Skip this key] [Open key]. Wrong passphrase: "That passphrase did not open the key." Unlimited retries. Decryption runs on a worker with a spinner and a **Cancel**. The `TextEdit` `String` cannot be zeroized by egui, so clear it explicitly after every attempt and on close.

### 5.5 Fixed refusal sentences (never contain key bytes)
- Old OpenSSL password format: "Convert it with `ssh-keygen -p -f <file>` and drop it again."
- DSA: "DSA keys are no longer accepted by OpenSSH or AWS. Not added."
- Public key: "This is a public key. It is not secret, so there is nothing to protect."
- Certificate: "This is a certificate, which is public. Not added."
- Over 64 KiB, binary, non-UTF-8, unknown, reparse point, cloud placeholder: "Not a key file." (placeholder: "This file is not downloaded yet. Make it available offline first.")
- KDF or RSA over caps: "SweepLoom cannot read this key file."

### 5.6 Key item detail
- List subtitle: `RSA 2048 · SHA256:Qm4h…`. Rows from Text fields: Type, Fingerprint [Copy], Public key [Copy] [Save .pub...], Comment, AWS fingerprint [Copy], File, Hosts.
- **Private key row** `•••••••• (hidden)`. [Show...] and [Copy] require **Windows Hello, or re-entering the vault passphrase where Hello is absent** (D6). A bare confirm is not enough. Show opens a modal with the OpenSSH PEM, a 30 s countdown and [Copy] [Hide]. The reveal counts in `secrets_on_screen`.
- **Copy** uses the history-excluded clipboard with auto-clear (`apps/sweeploom-gui/src/screens/vault_clip.rs:49-71`, `ClipHold` in `vault_job_types.rs:169-172`, `vault_apply.rs:48-57`). Docs must say any same-user process can read the clipboard during the hold.
- "Save .pub..." writes `<slug>.pub` to a folder (`-2`, `-3` if taken).
- Edit: title, tags, notes, `hosts` and custom fields. Key fields are read-only. Category cannot change. R3's `agent` (`off`/`ask`) and `hosts` become editable Text fields.
- `sk-*` keys are stored but marked "needs the security key". R3 must keep them out of agent use.

## 6. Parsing and crypto

No new encryption primitive. Keys sit inside the body seal (DEK, XChaCha20-Poly1305), which [02](02-vault-v3.md) hardens.

### 6.1 Safe file reading (`read_key_file`, worker thread)
1. Open **once**. Do all checks on that handle, never stat-then-read (TOCTOU).
2. Reject if the handle is not a regular file, or has `FILE_ATTRIBUTE_REPARSE_POINT`, or has `RECALL_ON_DATA_ACCESS` / `RECALL_ON_OPEN` (OneDrive placeholder; never trigger a download).
3. Reject if size is over 64 KiB. Then read with `take(64 KiB + 1)` and reject if the extra byte arrives (size can change).
4. Strip a BOM. Require UTF-8. Normalise CRLF, trim.
5. Compute SHA-256 of the bytes read. Keep the handle's file id for section 7.

`probe_key(bytes)` reads only headers:
- `BEGIN OPENSSH PRIVATE KEY` OpenSSH. `BEGIN RSA PRIVATE KEY` PKCS#1 (refuse if `Proc-Type: 4,ENCRYPTED`). `BEGIN PRIVATE KEY` PKCS#8. `BEGIN ENCRYPTED PRIVATE KEY` PKCS#8 encrypted. `BEGIN EC PRIVATE KEY` SEC1. `BEGIN DSA PRIVATE KEY` refuse. `PuTTY-User-Key-File-2:` or `-3:` PPK.
- `ssh-`, `ecdsa-sha2-`, `sk-` plus base64: public. `-cert-v01@openssh.com`: certificate. `BEGIN CERTIFICATE`: X.509, refuse.
- First line `Access key ID,Secret access key`: AWS CSV (K8). Other `.csv`: CSV import. Else `NotAKey`.

### 6.2 Parsing to the canonical key
`parse_key(bytes, file_name, pass) -> Result<ParsedKey, KeyError>`; the canonical form is an **unencrypted OpenSSH key** from `PrivateKey::to_openssh(LF)` with the comment set, so fingerprint, `.pub` and R3 signing need one code path.
- **OpenSSH:** `from_openssh`. If encrypted: check `kdf()` first. No passphrase gives `NeedsPassphrase`; wrong one gives `WrongPassphrase`.
- **PKCS#1:** `RsaPrivateKey::from_pkcs1_der`, then `RsaKeypair`, then `PrivateKey`.
- **PKCS#8:** dispatch on OID: rsaEncryption, id-Ed25519, id-ecPublicKey (P-256/384/521). Encrypted: `EncryptedPrivateKeyInfo::decrypt`.
- **SEC1:** `SecretKey::from_sec1_pem` per curve.
- **PPK:** `from_ppk(text, pass)`. A MAC failure maps to `WrongPassphrase`.

**KDF caps, checked before any KDF work** (a crafted file must not stall the app):

| KDF | Cap |
|---|---|
| bcrypt-pbkdf rounds | measure on the dev PC; cap so the worst case stays under about 5 s (2048 rounds can take about 20 s, so the cap is likely lower). Over it: `Unsupported`. |
| PBKDF2 iterations | fixed cap, set from a timing test (target under 5 s) |
| scrypt | N*r*p memory at most 256 MiB, time under about 5 s |
| PPK v3 Argon2 | ssh-key's `MAX_ARGON2_*` (verify values); also memory at most 256 MiB |
| RSA size | over 16384 bits: `Unsupported`. Under 2048: add, `weak = Some("RSA 1024")` |

All KDF work runs on a worker with Cancel (section 5.4).

### 6.3 Derived values
- `fingerprint = fingerprint(HashAlg::Sha256)`: `SHA256:<b64 no pad>`.
- `public_key = public_key().to_openssh()`. `key_type` text: "Ed25519", "RSA 4096", "ECDSA P-256", "Ed25519 security key".
- **AWS fingerprint (RSA only):** SHA-1 of the PKCS#8 DER, colon hex, lower case (`sha1` 0.10 already in the vault). **The DER must be canonical PKCS#8 v0 with no attributes**, the same bytes `openssl pkcs8 -topk8 -nocrypt -outform DER | openssl sha1 -c` hashes. Test it (section 12). Ed25519: AWS shows plain SHA-256, no extra field.
- Comment: from the key, else a paired `.pub`, else the file name without extension.

### 6.4 Hygiene
- `KeyError` is `NotAKey | TooLarge | NeedsPassphrase | WrongPassphrase | Unsupported(&'static str) | PublicOnly | Certificate`, each a fixed sentence. No `Display` or `Debug` holds file bytes, passphrases or offsets (like `import_csv.rs:3`).
- `KeyRow`, `KeyPick`, `ParsedKey`, `StoredKey` have hand-written **redacted `Debug`** (type and fingerprint only). `StoredKey` zeroizes `openssh` on drop, like `StoredPasskey` (`body_v1.rs:108-112`).
- Passphrases are `Zeroizing`. `main_secret_id(SshKey) = None` (`body_v2.rs:30-36`): no health or history checks.

### 6.5 Duplicates
`classify_keys` compares the `fingerprint` field of every `SshKey` entry: live gives `Duplicate`, trashed gives `InTrash`, same key twice in one batch gives Duplicate of the first. Repeated under the write lock inside `add_keys`, so two processes cannot add the same key. The field is trustworthy because it is read-only.

## 7. Original file handling

New `pub fn prepare_imported_trash(...)` in `crates/sweeploom-exec/src/manual_trash.rs`.
- Same checks as `prepare_trash` (`manual_trash.rs:93-108`): no symlinks, inside home, canonical identity. It skips only the `.ssh`/protected-name rule.
- **Same handle:** re-open the file, compare its file id to the one kept at read time, hash **through that handle**, compare to the imported SHA-256, and move it using that same handle (rename into the Recycle Bin by handle, or `apply_trash_*` with the identity re-checked). Never "hash, then move by path".
- Then `apply_trash_with` / `apply_trash_using`, as in `vault_import.rs:133-160`. **No permanent-delete fallback.** Refuse on removable or network drives (volume helper in `sweeploom-platform`, locate before coding).
- Failure toast: "The file old-box.pem could not be moved. Delete it yourself."

## 8. Vault API (`sweeploom-vault`)

```rust
// keys.rs
pub enum KeyProbe { Private, Public, Certificate, AwsAccessKeys, Csv, NotAKey }
pub fn probe_key(bytes: &[u8]) -> KeyProbe;
pub fn parse_key(bytes: &[u8], file_name: &str, pass: Option<&str>) -> Result<ParsedKey, KeyError>;
pub enum KeyStatus { New, Duplicate{name,title}, InTrash{name,title} }
pub fn classify_keys(folder: &Path, dek: &Dek, keys: &[ParsedKey]) -> Result<Vec<KeyStatus>>;
pub fn add_keys(folder: &Path, dek: &Dek, picks: Vec<KeyPick>, now_ms: i64) -> Result<KeysAdded>; // one mutate()
pub fn key_private(folder: &Path, dek: &Dek, name: &str) -> Result<Zeroizing<String>>; // GUI reveal only
pub(crate) fn key_material(entry: &Entry) -> Result<ssh_key::PrivateKey>;                // for R3
```
Stored shape: `key: {v:1, algorithm, bits, source: openssh|pkcs1|pkcs8|pkcs8_encrypted|sec1|ppk2|ppk3, was_encrypted, openssh, cert, imported_ms}`. Unknown `v` gives `Error::Newer`. `source` is display only. `cert` is public.
- `add_keys` uses `unique_name` (`items_util.rs:97-107`) and `clean_tags` (`items_save.rs:201`).
- `save_item`: new `SshKey` gives `Bad("SSH keys are added from a key file")`; category changes refused; read-only ids `key_type, fingerprint, public_key, comment, aws_fingerprint, file_name` come from the stored item.
- `field_secret` (`items_ops.rs:78-88`) is unchanged and has no `private_key` field. `token()` gives `NotToken`. `kind_of` (`mcp_vault.rs:100-106`) refuses the kind, so `vault_token` fails. `kind_name` gives `"ssh_key"` (`store.rs:243`). `subtitle` (`items_view.rs:58-86`) as in 5.6.
- `key_private` is called only after the Hello or passphrase check in the GUI job. Show and Copy go through it. No CLI or MCP route calls it.
- Trash and purge as other items (purge after 30 days, `vault_run.rs:165`). Rekey carries `key` (`items_rekey.rs`).
- `Entry` constructors to update (`key: None, drive: None`, or `Entry::plain(item)` from 02): `body_v2.rs:151`, `body_wire.rs:149`, `import_csv.rs:234`, `items_save.rs:60`, `items_util.rs:128`, `login.rs:103`, `store.rs:163,201`, `store_tests.rs:111`. An `Entry::plain(item)` helper avoids repeats.

## 9. CLI (`cmd_vault.rs` plus new `cmd_vault_key.rs`)

```
sweeploom vault add-key <file-or-folder>... [--title <text>] [--tag <tag>]... [--remove-original]
sweeploom vault key-pub <name>
```
- Needs an unlocked session (`open_session`, `cmd_vault.rs:134`). Same file reader as 6.1. `--title` for a single key only.
- Encrypted key: on a terminal use `rpassword::prompt_password`. Otherwise `SWEEPLOOM_KEY_PASSPHRASE`, else `skipped demo.pem: needs its passphrase`. **Docs must say** `SWEEPLOOM_KEY_PASSPHRASE` and `SWEEPLOOM_VAULT_PASSPHRASE` (`cmd_vault.rs:146`) are readable by any agent that has them in its environment.
- One output line per file, never key bytes: `added`, `exists ... stored as`, `skipped ... not a key file`. Exit 1 on any non-duplicate failure.
- `--remove-original` uses the section 7 helper. Prints `moved ... to the Recycle Bin` or `could not move ...; delete it yourself`.
- `key-pub` prints the public line. **No command prints the private key.** Add to `help()` (`cmd_vault.rs:42-66`).
- A same-user agent can run `add-key` (plant a key). R2 cannot stop that; see [01](01-phase0-consent.md) and [05](05-ai-key-use.md).

## 10. AWS access-key CSV (K8)

`probe_key` detects the header `Access key ID,Secret access key`. Create a Token item with `access_key_id` (Text) and `secret` (Secret), tag `aws`, instead of the password import (today it produces a broken login). Shown in the same confirm sheet as a "Token" row. Original-file prompt as in 5.3. `vault_token` still returns the secret in plaintext after approval; `docs/MCP.md` says so. D8: no `credential_process` with long-term keys; STS flow is a Phase 4 item in [05](05-ai-key-use.md).

## 11. GUI changes (`apps/sweeploom-gui`)

- **Router** `screens/vault_keydrop.rs`: `impl VaultScreen { pub(crate) fn key_drop(&mut self, ctx) -> bool }`, called from `app.rs` right after `self.vault.tick(..)` (line 219). On `true` set nav to Vault > Items. Remove the `dropped_files` read at `vault_import_ui.rs:19` and pass CSV paths to `import::read` from the router.
- **State** `vault_keys.rs`: `KeyImport { pending, pending_since, rows, asking_pass, pass: Zeroizing<String>, remove_originals, running, error, path }`. `KeyRow` holds path, file name, sha256, file id and `Ready | NeedsPass{bytes: Zeroizing} | Skipped`. Lock clears everything including `pending`.
- **UI** `vault_keys_ui.rs`: confirm sheet, passphrase sheet, path box, reveal modal with Hello or passphrase gate.
- **Jobs** (`vault_job_types.rs`, `vault_run.rs::run_rest`, `vault_apply.rs::apply_misc`): `KeyRead`, `KeyOpen`, `KeyAdd { picks, originals }`, `KeyPrivate` with the matching Done values; `on_opened` starts `KeyRead` when `pending` is set.
- **VaultApi seam** (`vault_api.rs:39-154`): `classify_keys`, `add_keys`, `key_private`, defaulting to `Fail::other("Adding keys is not available.")`. Implement in `vault_api_real.rs` and `vault_fake_api.rs`.
- **Plumbing:** `vault_parts.rs` (tint slots 7 for `SshKey` and 8 for `DriveKey`, names, `[Category; 9]`), `vault_edit.rs:60-88` (`SshKey => hosts`), `vault_edit_pane.rs:18-25`, `vault_field_extras.rs` (caption, private row), `vault_fields.rs` (act `RevealKey`), `vault_state.rs:207-215` (`+ keys.revealed()`), `vault_empty.rs`, `vault_cards.rs`, `vault_fake.rs` (two fake keys), `chrome/shots.rs` (shots `vault-key-hover/confirm/passphrase/detail/locked`).

## 12. File change list

**New:** `sweeploom-vault/src/keys.rs`, `keys_parse.rs`, `keys_wire.rs`, `keys_tests.rs`, `keys_parse_tests.rs`; `sweeploom-cli/src/cmd_vault_key.rs`; GUI `vault_keydrop.rs`, `vault_keys.rs`, `vault_keys_ui.rs`, `vault_keys_tests.rs`; `docs/VAULT-KEYS.md`; additions to `docs/CLI.md` and `docs/MCP.md` (kind `ssh_key`; `vault_token` returns plaintext).

**Touched:** vault `Cargo.toml`, `lib.rs`, `items.rs:14-29` (`SshKey`), `body_v2.rs`, `body_wire.rs`, `store.rs:243-253`, `items_save.rs:43-105`, `items_view.rs:58-86`, the Entry sites in 8; exec `manual_trash.rs`; CLI `cmd_vault.rs:16-66`; GUI files in 11. Schema, backup naming and `store_write.rs:72` / `items_rekey.rs:196` changes belong to [02](02-vault-v3.md).

## 13. Tests

**Fixture keys and push protection.** Committed private keys trip GitHub push protection. Do not commit RSA fixtures that secret scanners match without an allowlist.
- Generate Ed25519 and EC keys **at test time** (in-memory, or `ssh-keygen` into a temp dir).
- Only RSA, PKCS#1 and PPK fixtures stay on disk (slow keygen in debug). Put them in `crates/sweeploom-vault/testdata/keys/TEST-ONLY-*` with `expected.json` (fingerprints, AWS fingerprint), and add an allowlist entry for that folder in the repo's secret-scan config before the first push. Verify the push is accepted before relying on it.

**Vault crate**
1. Each format parses, plain and encrypted (right and wrong passphrase): OpenSSH Ed25519/RSA-3072/P-256/384/521, `sk-ed25519`, PKCS#1 RSA-2048, PKCS#8 RSA/Ed25519/encrypted, SEC1, PPK v2 and v3. Fingerprint equals `expected.json`.
2. Refusals: legacy encrypted PEM, DSA, X.509, bare `.pub`, random bytes, CSV probe, over 64 KiB, bcrypt over cap (refused in under 50 ms), PBKDF2 and scrypt over cap, RSA 1024 (added with `weak`).
3. Tolerance: CRLF, BOM, trailing spaces, blank lines.
4. Same key in PKCS#1 and OpenSSH gives one fingerprint. `to_openssh` round-trips.
5. AWS fingerprint equals the `openssl pkcs8 -topk8 -nocrypt -outform DER | openssl sha1 -c` value (canonical v0 PKCS#8).
6. Hygiene: `{:?}` of `ParsedKey`, `StoredKey`, `Entry`, `KeyPick`, `KeyRow` has no 16-char substring of the key base64; same for every `KeyError` and `Error` text; `serde_json` of summaries has no `PRIVATE KEY`.
7. Body: schema 3 round-trip with `key`; a frozen schema-2 parser returns `Error::Newer`.
8. `save_item` refuses new `SshKey` and category change, ignores draft edits to read-only fields, keeps `hosts`. `field_secret(name,"private_key")` errs. `token()` gives `NotToken`. `key_private` returns the PEM.
9. Duplicates: live, trashed, twice in one batch, two processes via `mutate_shared`.
10. Rekey with rotation keeps the key.

**Safe reading:** a reparse point, a symlink, a OneDrive placeholder (attribute set) and a file that grows past 64 KiB between open and read are all refused; a folder of 300 entries stops at 200.

**Exec:** `prepare_imported_trash` refuses a hash mismatch, a file replaced after read (different file id), outside home, symlinks; allows `~/.ssh/id_x` on match; `prepare_trash` still refuses `.ssh`.

**CLI:** `add-key` into a temp vault (output lines, exit codes, second run prints `exists`, no key bytes in stdout or stderr); `key-pub`. MCP: `vault_token` on a key errors; `vault_items` lists `ssh_key` with no fields (`mcp_vault_tests.rs`). K8: CSV creates a Token item.

**GUI (fake API):** router (CSV, key, nothing usable); locked reads no file and sets `pending`; unlock queues `KeyRead`; pending expires after 10 min and on Lock; confirm sheet shows both fingerprints and the Add count equals New rows; wrong then right passphrase, field cleared after each; Show and Copy refuse without the Hello or passphrase result; `secrets_on_screen` is +1 only while the modal shows; shots at both scales; UI copy check.

**Manual (Windows):** drag a `.pem` from Downloads onto Overview while locked, unlock, add, Recycle Bin; drag `.ssh` and check `.pub` pairing; run elevated and use the path box.

## 14. Packages

Order: K1 (after vault v3 Phase 1) -> K2 -> K3 -> (K4 and K5 in parallel) -> K6 -> K7 -> review. K8 after K3.

| Package | Content | Model / effort |
|---|---|---|
| **K1** Format | `Category::SshKey`, `Entry.key`, wire, exhaustive matches, Entry sites (schema 3 comes from 02) | sonnet high |
| **K2** Parse | `keys_parse.rs`, safe reader, KDF caps and timing tests, crates and features, fixtures, AWS fingerprint | sonnet high |
| **K3** Operations | `keys.rs` classify/add/private, `save_item` rules, subtitle | sonnet medium |
| **K4** CLI | `add-key`, `key-pub`, help, tests | sonnet medium |
| **K5** GUI | router, overlay, sheets, jobs, reveal gate, fake data, shots | sonnet medium |
| **K6** Original file | same-handle trash helper, wiring in GUI and CLI, volume check | sonnet medium |
| **K7** Docs | `VAULT-KEYS.md`, `CLI.md`, `MCP.md` | haiku low |
| **K8** AWS CSV | detect header, Token items, tests | sonnet medium |
| **Review** | adversarial pass on K1-K3 and K6 (secret leakage, lockout, TOCTOU) | opus high |

## 15. Threat model (R2 part)

| Attacker | Can | Cannot |
|---|---|---|
| Has the stick | See the vault exists and its size. | Learn that keys exist, their count, fingerprints or public keys. All are in the body ciphertext. |
| Stick + vault passphrase | Read every key **without** its own passphrase (import stores the decrypted form). | Anything more. The trade-off is explicit. |
| Copy of the PC disk | Read kept original files, Recycle Bin copies, shadow copies, OneDrive and backups. Unseal the DPAPI session. | Removing the original shrinks this but does not end it. The UI says so. |
| AI agent over MCP | List items of kind `ssh_key` with names and tags. | Get the private key. No MCP tool returns `Entry.key`. |
| Same-user agent with a shell | Run `add-key`; read the environment passphrase variables; unseal the DPAPI session and decrypt the vault itself while unlocked. | Get the key from any SweepLoom command (no CLI export). Same-user is not a boundary R2 can enforce; see 01 and 05. |
| Agent clicking the GUI (UI Automation) | Click a plain confirm. | Pass the Show/Copy gate, which needs Hello or the passphrase (D6). Hello is not a cryptographic boundary: `UserConsentVerifier` returns a bool to a same-user process. Say so in the docs. |
| Crafted key file | Make the import refuse it. | Stall the app (64 KiB, KDF caps, worker with Cancel) or leak bytes into errors (fixed sentences). |
| Future quantum computer | Break the SSH keys from their public keys. | Break the vault: XChaCha20-Poly1305 with a 256-bit DEK holds under Grover. PQ SSH keys are a later R3 item. |
