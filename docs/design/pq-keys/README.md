# Design: post-quantum drive encryption, key import, AI key use

Status: **design, not built.** Branch `build2` at `79364f3`. Nothing here is implemented yet.

## What the owner asked for

- **R1.** Everything SweepLoom stores on a USB stick (drive sync folders, a GitHub repo working copy, vault backups) is encrypted, and the encryption is post-quantum.
- **R2.** Dragging a key file (for example an AWS EC2 `ssh-key.pem`) onto the SweepLoom window adds it to the vault.
- **R3.** An AI agent (Claude Code and others, through the SweepLoom MCP server or CLI) can *use* vault keys without ever *seeing* them.

## What is true today (checked 2026-12-15)

| Area | Today | Where |
|---|---|---|
| Drive sync folders | Copied as plain bytes. Manifest, journal and archive are plain too. | `crates/sweeploom-drivesync/src/copy.rs:91-111` |
| Drive warning | The editor says the drive is not protected by BitLocker. | `apps/sweeploom-gui/src/drives/ui_editor.rs:135` |
| Drive identity | Volume serial + a plain marker UUID. A copied marker is trusted (`MarkerOnly`). | `apps/sweeploom-gui/src/drives/state.rs:96-122` |
| Vault | Argon2id + XChaCha20-Poly1305. Symmetric, so already quantum-resistant, but no AAD and minimum Argon2 settings. | `crates/sweeploom-vault/src/crypto.rs:23-78` |
| Windows Hello slot | Key derived from an RSA-2048 signature (Shor-breakable). Travels in every drive copy. | `crates/sweeploom-vault/src/hello_slot.rs:26-32` |
| Post-quantum KEM/signatures | None anywhere in the workspace. | `Cargo.lock` |
| Drag and drop | CSV password import only. | `apps/sweeploom-gui/src/screens/vault_import_ui.rs:16-21` |
| Key items | No category for SSH/PEM keys. | `crates/sweeploom-vault/src/items.rs:14` |
| AI access | `vault_token` returns the secret in plain text after approval. | `crates/sweeploom-cli/src/mcp_vault.rs:50-60` |
| **Approval** | **An agent can approve its own request**: `decide` only checks the request file exists. | `crates/sweeploom-vault/src/consent.rs:94-113` |

A live test synced a GitHub clone to a folder through the real engine: 618 files, `git fsck` clean, files byte-identical and readable on the "stick". After `git status` ran on the stick copy, the next sync left `.git\index (drive copy …)` inside `.git` (KeepBoth conflict rule).

## The plan in one paragraph

Fix the approval hole first (Phase 0). Then one vault format bump (v3) that hardens the vault and makes room for SSH keys and drive keys. On top of it, in parallel: drive encryption with a per-drive 256-bit key and only symmetric primitives (post-quantum by construction, no key exchange to harvest), and key-file import by drag and drop. Last, SweepLoom becomes an SSH agent: the AI runs `ssh`, `scp`, `git push` and the key never leaves the SweepLoom process; each use is approved by a person.

## Documents

| File | Covers |
|---|---|
| [01-phase0-consent.md](01-phase0-consent.md) | Self-approval fix, `MarkerOnly` → confirm, strip Hello slots from drive copies |
| [02-vault-v3.md](02-vault-v3.md) | Vault header v3, body schema 3, AAD, Argon2 upgrade, Hello v2, migration |
| [03-drive-encryption.md](03-drive-encryption.md) | R1: sealed drive format `pq-sym-v1`, engine, restore, threat model |
| [04-key-import.md](04-key-import.md) | R2: SSH/PEM key items, drag and drop, CLI `vault add-key` |
| [05-ai-key-use.md](05-ai-key-use.md) | R3: SSH agent, consent card, MCP `vault_ssh_keys` / `vault_ssh_exec` |

## Key hierarchy

```
Vault passphrase ─Argon2id(64 MiB, t=3, p=1)─► KEK_pass ─┐
Passkey PRF ─HKDF─► KEK_prf ─────────────────────────────┤ wrap(DEK), per-slot version/AAD flag
Hello v2: HKDF(signature ‖ DPAPI pepper) ─► KEK_hello ───┘ (hello[] never written to drives)
                         │   wrap AAD = "sweeploom/vault/v3/wrap/<kind>\0" ‖ vault id ‖ slot data (02 §3.3)
DEK (32 B) ─XChaCha20-Poly1305, AAD = "sweeploom/vault/v3/body\0" ‖ vault id─► vault body schema 3
   ├─ Login / Password / Token items
   ├─ Passkey private parts (P-256)
   ├─ SshKey private parts (Entry.key, outside Item: never returned by vault_token)   ← R2, R3
   └─ DriveKey {DMK, recovery code, marker, key_id, last_gen per job}                ← R1
                         │
DMK (32 B per drive) ─HKDF─► marker MAC key, name key, index key, journal key, per-file keys
   └─ optional recovery wrap in seal.json under a 256-bit recovery code

On the PC, DPAPI user scope: session DEK (idle expiry), DMK copy per drive (D2), Hello pepper.
On the stick: drive.json, seal.json (MAC + recovery wrap), sealed objects, vault copies without hello[].
```

## What "post-quantum" means in this design

- **Literally true for the stick.** Every byte SweepLoom writes is protected by 256-bit symmetric keys (XChaCha20-Poly1305, HKDF-SHA-256, HMAC-SHA-256). Shor's algorithm does not apply; Grover leaves 128-bit security (NIST category 5 reasoning). There is no key exchange, so nothing can be recorded now and decrypted later.
- **ML-KEM is reserved, not shipped in v1.** A KEM only helps when the writer must not be able to read (a "write-only PC"). Here the same person writes and reads and the PC already holds the sources in plain form; the review scored the ML-KEM design lower on data-loss risk. The format keeps a `suite` byte so ML-KEM-768 + X25519 can be added as suite 2 (D1).
- **Not quantum-safe and cannot be made so by SweepLoom alone:** P-256 passkeys and RSA/Ed25519 SSH keys authenticate to servers that choose the algorithm. Storing them encrypted protects the storage, not the login. SSH sessions themselves use `mlkem768x25519-sha256` key exchange when the client supports it (OpenSSH 9.9+). Checked on the owner's PC: the in-box `OpenSSH_for_Windows_9.5p2` has no post-quantum key exchange; Git's `OpenSSH_10.3p1` (scoop) offers `mlkem768x25519-sha256` and `sntrup761x25519-sha512`. This is why D7 prefers the Git Bash socket.
- **Weak links outside cryptography:** the vault passphrase, and DPAPI on domain-joined PCs (the domain backup key is RSA).

## Decisions for the owner

The documents assume the **recommended** option. Each file says what changes otherwise.

| # | Decision | Recommended |
|---|---|---|
| D1 | Drive encryption model | Symmetric 256-bit drive key now; ML-KEM write-only mode as a later suite 2 |
| D2 | Keep a DPAPI copy of the drive key so auto-sync runs while the vault is locked | On, with a setting "sync encrypted drives only while the vault is unlocked" (suggested on domain PCs) |
| D3 | Recovery code when a drive is encrypted | Offered and encouraged, not forced; 256-bit; "code + drive = everything" warning |
| D4 | Vault hardening (header v3) | Yes: Argon2 64 MiB t=3, 12-char minimum for new passphrases, AAD, Hello v2, strip Hello from drive copies, offer key rotation. Older builds can no longer open the vault |
| D5 | How a person approves AI key use | Windows Hello per Allow (click + warning without Hello); default "once", optional 5/15/60 min bound to key + server + user |
| D6 | Show / copy a private key | GUI only, behind Hello or passphrase; no CLI or MCP export |
| D7 | SSH transports | SweepLoom pipe for Windows OpenSSH, Cygwin socket for Git Bash ssh (post-quantum key exchange); not the default Windows agent unless turned on |
| D8 | AWS access keys | No `credential_process` with long-term keys; short-lived STS later; steer to IAM Identity Center |

Defaults that are not open decisions: never auto-delete original key files or leftover plain files (always ask); encryption is per drive; an encrypted GitHub repo is restored, not used in place (a git-bundle job can follow); `MarkerOnly` asks before syncing a plain drive.

## Phases

| Phase | Content | Depends on |
|---|---|---|
| 0 | Approval fix (GUI control pipe; CLI `approve` needs Hello or a console passphrase); `MarkerOnly` → confirm; strip `hello[]` from drive copies | nothing, ship first |
| 1 | Vault v3: header, AAD, Argon2 upgrade, Hello v2, body schema 3 with `Entry.key` and `Entry.drive` | nothing |
| 2a | R2 key import: format, parsing, CLI, GUI drop, trash helper | 1 |
| 2b | R1 drive encryption: crypto core + test vectors, index/journal, sealed engine, DriveKey API, GUI, CLI restore | crypto core: nothing; the rest: 1 (restore by session: 0) |
| 3 | R3 SSH agent: spike, `sweeploom-sshagent` crate, transports, GUI key daemon + consent card, MCP and CLI | 0, 2a |
| 4 | Optional: ML-KEM suite 2, AWS STS, use-only key wrap, git-bundle job | 1-3 |

Status (2026-12-16): Phase 0 is done on `build2` (up to 34a35e9). Where it differs from 01-phase0-consent.md:
- The CLI `approve` uses the console passphrase only, with no Hello prompt. It first shows the app's record of the request and asks y/N.
- Each request is bound to the requester's vault: HMAC-SHA256 under a key derived from the vault key, over id, op, name, rp_id and user_name.
- The control pipe is Windows only. On other systems, and on PCs where Roaming AppData is redirected, MCP approvals are off.
- Folder jobs never copy vault files or `vault.slv.lock`.
- Every drive arrival strips Hello data from vault files anywhere in the sync folder, the archive and leftovers, under the folder's vault lock.

## Must be verified online before coding

- `hkdf` 0.12.x on hmac 0.12 / sha2 0.10; the `stream` feature of `chacha20poly1305` 0.10.1.
- `ssh-key` latest release, its `encryption`, `ppk`, `rsa`, `ed25519`, `ecdsa` features, and which `rand_core` / `sha2` / `argon2` it pulls; `rsa` and RUSTSEC-2023-0071 (Marvin).
- Windows OpenSSH: does `SSH_AUTH_SOCK` accept a named pipe path; the Git Bash (MSYS) socket handshake (spike S1).
- For suite 2 only: `ml-kem` release status and its `rand_core` generation, the X-Wing draft revision and test vectors.
- `tokio` is banned in `deny.toml`, so agent and pipe code must not use `ssh-agent-lib`.
