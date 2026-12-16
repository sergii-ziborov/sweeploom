# R3: the AI uses vault keys without seeing them
Part of the pq-keys design set. See [README.md](README.md) for the overview, decisions D1..D8 and phases.
Related: [01-phase0-consent.md](01-phase0-consent.md) (P0, required first), [02-vault-v3.md](02-vault-v3.md) (body schema 3), [04-key-import.md](04-key-import.md) (how SSH keys enter the vault).

Status: design only. Facts come from the code at branch build2. Items marked **verify** are checked by spike S1.

## 1. Goal and limits
Goal: an AI agent (Claude Code, Codex, Cursor) can run `ssh`, `scp`, `git push` over SSH and `git commit -S` with a vault SSH key. The private key never leaves SweepLoom. A person approves each use, or a narrow grant.

Non-goals in v1:
- Defence against an AI that runs arbitrary code as the same Windows user (see section 8).
- Adding keys through the agent (`ssh-add`). Keys enter only through the GUI (R2).
- Agent forwarding (off), RSA decryption (never offered to agents), a header-injecting HTTP proxy (HTTP stacks are banned, `deny.toml:15-16`).
- PQ SSH user keys. OpenSSH has none released **verify**.

Assumed decisions (see README):
- D5: Hello for every Allow; "Once" is the default; 5/15/60 min grants; unknown-server-once path; CLI `approve` needs Hello or a real terminal.
- D6: Show/Copy of a key only in the GUI. No CLI or MCP export.
- D7: SID pipe plus Cygwin socket; "default Windows agent" off; prefer PQ and report it; "Require PQ" is opt-in.
- D8: no `credential_process` with long-term keys.

## 2. Prerequisite: self-approval is open today (P0)
- `consent::decide` only checks that `<id>.json` exists, then writes the word (`consent.rs:94-100`). `wait` accepts any `<id>.decision` file that holds `approved` (`consent.rs:73`, `102-113`).
- `sweeploom vault approve <id>` (`cmd_vault.rs:27`, `121-132`) checks nothing. An agent with a shell can approve its own `vault_token` request.
- The GUI path (`vault_api_real.rs:213-218`) writes the same file.

R3 must not ship before P0 (see 01-phase0-consent.md): decisions move to a GUI control pipe, decision files are removed, and CLI `approve` needs Hello or a passphrase typed on a real terminal (env var ignored). P0 closes only the documented interfaces. A same-user program can still unseal the DPAPI session (`cmd_vault_seal.rs:14`) and open the vault. Section 9 says what that means.

Other facts that shape the design:
- tokio is banned (`deny.toml:14`), so `ssh-agent-lib` is out. The agent uses std threads and a hand-written codec.
- A named-pipe server exists in `sweeploom-disks/src/win/pipe_sys.rs` (`CreateNamedPipeW` at line 100, `GetNamedPipeClientProcessId` at 184, `image_of` at 251). The workspace forbids `unsafe`, so the code moves to `sweeploom-oskit`.
- Windows ssh here is 9.5p2 with no PQ key exchange. Git for Windows ships ssh 10.3p1 with `mlkem768x25519-sha256`. Claude Code's Bash tool runs Git Bash, so its `ssh` is the 10.3 build. That build cannot open Windows pipes. It needs a Cygwin-style socket.

## 3. Architecture
```
 AI shell (Git Bash / PowerShell)       AI MCP host
   ssh, git, ssh-keygen -Y                sweeploom mcp (client only)
        | agent protocol                    | vault_ssh_keys / vault_ssh_exec
        v                                   v  control pipe (JSON lines)
 +--------------------------------------------------------------+
 | SweepLoom GUI process: "keyd" worker threads                 |
 |  T1 \\.\pipe\sweeploom-ssh-agent-<SID>   (Windows OpenSSH)    |
 |  T2 Cygwin socket file + 127.0.0.1 TCP   (Git Bash ssh)       |
 |  T3 Unix socket                          (macOS/Linux)        |
 |  ticket endpoints (one per vault_ssh_exec)                    |
 |  sweeploom-sshagent: codec, classify, bind, policy, audit     |
 |  consent: in-memory channel -> card -> Hello -> reply         |
 +--------------------------------------------------------------+
```

- The host is the GUI process in v1. It already holds the unlocked DEK, the tray, the approvals banner (`vault_approvals.rs`) and Windows Hello (`oskit/hello.rs`). If the GUI is not running, the agent is not running, and the tools say so.
- **Signing happens only inside the GUI process.** The MCP process and the CLI never decrypt SSH keys.
- Agent consent never uses `vault-pending/`. It uses the P0 control pipe.

### Key storage (contract with R2)
SSH keys live in `Entry.key: StoredKey` (OpenSSH, unencrypted inside the vault body), outside `Item`, as designed in 04-key-import.md. `field_secret` and `vault_token` can never return them. This replaces any `private_key` Secret field and its 16 KiB limit.

The item has these editable **Text** fields: `agent` (`off` | `ask`, default `off`), `hosts` (optional allow-list, see 6), `public_key`, `fingerprint`, `key_type` (the read-only ids of [04-key-import.md](04-key-import.md) section 8). Body schema 3 and header v3 are shipped once ([02-vault-v3.md](02-vault-v3.md)). `sk-*` (security-key) handles cannot sign in software. They are stored, marked "needs the security key", and kept out of the agent.

### Key handling in memory
- Decode the key from the vault **per signature**, sign, and drop it at once. No decoded-key cache. All buffers are `Zeroizing`.
- Crash dumps: in `oskit` (where `unsafe` is allowed) register the decoded-key buffer with `WerRegisterExcludedMemoryBlock` and `VirtualLock` it, so it stays out of WER and LocalDumps dumps, the pagefile and hiberfil.
- Nothing is written to a temp file. Keys are dropped when the vault locks.

## 4. Agent protocol subset
Framing: `uint32 len || byte type || body`, `len <= 256 KiB`. A bad or larger frame closes the connection.

| Type | Message | Behaviour |
|---|---|---|
| 11 | REQUEST_IDENTITIES | Reply 12 with agent-enabled keys only (`blob`, comment = item name). 30 per minute per client. Vault locked: n=0 and a toast "Unlock the vault to use SSH keys". |
| 13 | SIGN_REQUEST | Classify (5), check policy, consent if needed, reply 14 or 5. RSA flags 0x04 = `rsa-sha2-512`, 0x02 = `rsa-sha2-256`. **Flag 0 (SHA-1) is refused.** |
| 27 | `session-bind@openssh.com` | `hostkey, session_id, sig, is_forwarding`. Verify `sig` over `session_id`. Good: record the bind, reply 6. Bad: poison the connection, reply 5. |
| 27 | `query` | Reply 6 listing `session-bind@openssh.com`. Other extensions: 28. |
| 17-23, 25, 26 | add/remove/lock/smartcard | 5 FAILURE, logged as `refused`. The agent is read-only. |

Limits: 16 connections, 10 min idle timeout, one pending consent per connection.

## 5. Request classification
SweepLoom signs only data it can parse. This stops cross-protocol use of the key (a TLS transcript, a JWT).

- **Login:** `string session_id, byte 50, string user, "ssh-connection", method, TRUE, alg, keyblob` (plus `hostkey` for `publickey-hostbound-v00@openssh.com`). Checks:
  - `keyblob` equals the requested key.
  - `session_id` equals the session id of the connection's last session-bind.
  - A hostbound host key equals the bound one.
  - Any bind with `is_forwarding=true` is refused unless "Let servers ask through agent forwarding" is on.
  - Result: `Login { user, host_key_fp, forwarded }`.
- **SSHSIG:** data starts with `"SSHSIG"`, then namespace, empty reserved, `hash_alg` in {sha256, sha512}, hash. Result: `Sign { namespace }`. `git` means a commit or tag. Other namespaces are shown literally.
- **Anything else:** `Unknown`, always refused, logged `refused: unknown data`.

**No session-bind (client without it).** PuTTY, libssh2/libgit2, Go x/crypto and Paramiko do not send it. The default is refuse. The card then offers an explicit **"Unknown server, once"** choice. It binds nothing to a host, creates **no grant**, needs Hello, and is logged as `unbound`. A per-key `hosts` list cannot match an unbound request, so for a key with `hosts` set the choice is not offered.

## 6. Consent card, grants, host labels
**Per-key policy:** `agent = off | ask`. After import it is `off`. R2's drop card asks "Let apps use this key through SweepLoom? You approve each use."

**Optional `hosts`:** a comma list of host patterns or fingerprints (like `ssh-add -h`). A sign for any other server is refused without asking.

**Grant model (D5).** Held in memory only.

```
Grant { id, key_fp, purpose: Login{host_key_fp, user} | Sign{namespace},
        client_image: Option<PathBuf>, expires: Instant, uses_left: u32 (default 50) }
```

- "Once" (default) creates no grant. "5 / 15 / 60 min" creates one grant bound to **key + host key + user** (or key + namespace).
- Grants end when: the vault locks; Windows locks or sleeps (`DeviceEvent::SessionLocked`, see `disks/devices.rs`, `drives/feed.rs`); the GUI exits; the key item is edited or deleted; or the person clicks "Stop all".
- Limits: 5 pending cards in total (more: immediate FAILURE); 3 denials in 60 s from one client chain gives 5 min auto-deny; 60 signatures per minute per grant and 500 per hour overall; a card times out after 60 s.

**Proof of presence.** Hello for every Allow where Hello exists, otherwise a click with a warning. Add `oskit::hello::verify(message, hwnd)` (today `hello.rs` has only `supported`, `create`, `sign`, `delete`), using `UserConsentVerifier` via `IUserConsentVerifierInterop` behind the `ui` feature (windows features `Security_Credentials_UI`, `Win32_System_WinRT`) **verify**. Hello is not a cryptographic boundary: it returns a bool to a same-user process. S1 keeps a PIN-via-SendInput test, and the wording stays honest.

**Card.** It extends `vault_approvals.rs` and keeps the 1 s `REVIEW_DELAY` (line 17). Text comes from structured fields cleaned with `plain()`. It is raised **at sign time** and shows the bound host key.

```
An app wants to use your SSH key
Key:      demo2-ec2-key  (RSA 2048, SHA256:q1W...9xk)
For:      sign in as ec2-user to 3.121.40.7 (from your known_hosts file)
          server key SHA256:Z3f...a0Q   [new server]
Asked by: ssh.exe <- bash.exe <- claude.exe  (process 18244)
          [ Allow once ]  [ Allow 15 min ]  [ Deny ]
```

Other "For:" lines: `sign a git commit or tag`, `sign data for "file"`, `unknown server (client sent no session-bind) - once only`.

**Host label rules.** `known_hosts` is writable by the agent, so a name from it can lie.
- A plain label (no suffix) comes only from (1) built-in pinned fingerprints for github.com, gitlab.com, bitbucket.org, and (2) the name in a `vault_ssh_exec` ticket the person approved.
- Any name taken from `~/.ssh/known_hosts` is shown as `<name> (from your known_hosts file)`.
- No match: the card shows the fingerprint only.

**Client identity.** T1: `GetNamedPipeClientProcessId`. T2: the 127.0.0.1 peer port mapped to a PID with `GetExtendedTcpTable(TCP_TABLE_OWNER_PID_CONNECTIONS)` (`sweeploom-network/src/windows_estats.rs`). T3: `SO_PEERCRED` / `LOCAL_PEERPID`. The parent chain (4 levels, `image_of`) is informational only, because a same-user process can fake it. SweepLoom cannot tell a person's `ssh` from the AI's, so the policy treats both alike.

## 7. Transports
### T1: Windows named pipe (in-box OpenSSH 9.5)
- Name is **always SID-suffixed**: `\\.\pipe\sweeploom-ssh-agent-<SID>`. Published in `<app_data>/ssh-agent.json`. There is no un-suffixed fallback.
- Created with `PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED`, `PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS`, thread per connection.
- DACL `D:P(A;;GA;;;SY)(A;;GRGW;;;<user SID>)`. Unlike `pipe.rs:23`, no `BA`.
- **Squatting defence.** If `FIRST_PIPE_INSTANCE` fails, someone already owns the name. SweepLoom does not fall back silently. It raises a warning ("another program holds the SSH agent pipe") and keeps the agent off. Tools that read `ssh-agent.json` always get the SID name. The control-pipe client checks that the server's full image path is the SweepLoom GUI exe and that it runs under the same SID (pattern from `pipe.rs:52-62`).
- **verify S1:** Win32-OpenSSH 9.5 accepts `SSH_AUTH_SOCK=\\.\pipe\...` and `IdentityAgent \\.\pipe\...`. Its default is `\\.\pipe\openssh-ssh-agent`.
- Optional toggle "Be the default agent for Windows" serves `\\.\pipe\openssh-ssh-agent`. Off by default, offered only while the Windows `ssh-agent` service is disabled.

### T2: Cygwin socket (Git Bash, ssh 10.3, PQ-capable)
- File `<app_data>/ssh-agent.sock` (user-only ACL) holds exactly `!<socket >PORT s AAAAAAAA-BBBBBBBB-CCCCCCCC-DDDDDDDD`: four uint32 hex words, a fresh 128-bit secret from `OsRng` each start. Listen on `127.0.0.1:PORT`, ephemeral port.
- Handshake: client sends 16 bytes (the four words, little-endian); the server compares in constant time and echoes them (mismatch closes); client sends 12 bytes (pid, uid, gid as LE u32); server replies with its own 12 bytes; then the agent protocol. **verify S1** against Git for Windows' msys-2.0.dll.
- `ssh-agent.json` also carries `socket_posix` (`/c/Users/<u>/...`).

### T3: Unix socket
Linux `$XDG_RUNTIME_DIR/sweeploom/agent.sock`; macOS `$TMPDIR/sweeploom-<uid>/agent.sock` (under the 104-byte limit). Directory 0700, socket 0600, peer uid must match.

### `ssh-agent.json` (no secrets)
```json
{"v":1,"pid":4242,"started_ms":1765800000000,
 "pipe":"\\\\.\\pipe\\sweeploom-ssh-agent-S-1-5-21-...",
 "socket":"C:\\Users\\u\\AppData\\Local\\SweepLoom\\ssh-agent.sock",
 "socket_posix":"/c/Users/u/AppData/Local/SweepLoom/ssh-agent.sock"}
```

### Control pipe and tickets
`\\.\pipe\sweeploom-keyd-<SID>`, JSON lines, 1 MiB cap, `Lines` framing from `disks/src/win/pipe.rs:28-50`. This is the same pipe P0 uses for decisions.

```
-> {"v":1,"op":"ticket","key":"demo2-ec2-key","user":"ec2-user","host":"3.121.40.7",
    "port":22,"command":"uname -a","transport":"cygwin|pipe","client_pid":9120}
<- {"v":1,"ok":true,"endpoint":"...","pub_file":"...","expires_ms":...}
<- {"v":1,"ok":false,"error":"denied|locked|timeout|key is off"}
```

A ticket endpoint serves one key, accepts one connection (plus ProxyJump hops on the same ticket, each shown on the card), signs only `Login{user == ticket.user}`, records the bound host key, and expires after 60 s or on close.

## 8. MCP tools and CLI
**`vault_ssh_keys`** (read-only). No arguments. Returns `{agent:{running, unlocked, pipe, socket}, keys:[{name, algorithm, fingerprint, public_key, agent, hosts, pub_file}]}`. Public data only.

**`vault_ssh_exec`** (`WriteClass::HumanGate`, no `confirm` argument, like `vault_token`). Arguments: `key`, `target` (`user@host`), `command`, `port?` (22), `timeout_s?` (120, max 600), `stdin?` (max 64 KiB).
- Validation: `user` matches `[a-z_][a-z0-9_.-]{0,31}`; `host` is a DNS name, IPv4 or `[IPv6]`, no leading `-`.
- The card shows the exact command and the bound host key.
- The command line uses **`-F none`**, so the agent cannot redirect the connection through `HostName`, `ProxyJump` or `ProxyCommand` in a user config. All options are explicit:

```
<ssh> -F none -o IdentityAgent=<ticket endpoint> -o IdentitiesOnly=yes -o IdentityFile=<pub_file>
      -o UserKnownHostsFile=<app_data>/ssh/known_hosts -o GlobalKnownHostsFile=none
      -o StrictHostKeyChecking=accept-new -o BatchMode=yes -o ForwardAgent=no
      -o ClearAllForwardings=yes -o RequestTTY=no -o PKCS11Provider=none
      -E <tmp log> -v -p <port> <user>@<host> -- <command>
```

- `known_hosts` is SweepLoom-managed (`<app_data>/ssh/known_hosts`), not `~/.ssh/known_hosts`. New servers are learned there only after approval.
- `<ssh>` is Git's OpenSSH (>= 9.9, PQ-capable, T2 ticket) if found, else `C:\Windows\System32\OpenSSH\ssh.exe` (T1 ticket).
- "Require post-quantum" adds `-o KexAlgorithms=mlkem768x25519-sha256,sntrup761x25519-sha512,sntrup761x25519-sha512@openssh.com` and fails closed.
- Returns `{exit_code, stdout, stderr (<=256 KiB each, truncated flag), kex, post_quantum, host_key, new_server}`. `kex` is read from the `kex: algorithm:` line of the `-E` log, which is then deleted. No key material is returned.

`vault_ssh_sign` is not in v1 (git signing works through the agent with `key::` plus `ssh-keygen -Y sign -U`).

Both tools are added in `mcp.rs:101-114` and `surface.rs`, and the surface test (`published_mcp_surface`, `surface.rs:278`) is extended. Doc comments say "Private keys are never returned."

**CLI `sweeploom ssh`** (new `cmd_ssh.rs`):
- `env [--shell bash|powershell|cmd]`: prints `SSH_AUTH_SOCK` for the right transport (bash: T2 socket path; PowerShell: T1 pipe).
- `keys`: same data as `vault_ssh_keys`.
- `setup-git [--global]` (`CliWrite`): sets `gpg.format=ssh`, `user.signingkey=key::<public key>`, `gpg.ssh.program`. It does not touch `core.sshCommand` unless `--ssh` is given.
- `log [--tail N]`: prints the audit log. `stop`: ends all grants (allowed for anyone: it only removes access).
- No `approve` for SSH. Approval is only in the GUI with Hello.

Claude Code setup on Windows: Bash tool: `export SSH_AUTH_SOCK=/c/Users/<u>/AppData/Local/SweepLoom/ssh-agent.sock` in `~/.bashrc`. PowerShell: `$env:SSH_AUTH_SOCK='\\.\pipe\sweeploom-ssh-agent-<SID>'`. Do not put one value in Claude's `settings.json` `env` for both shells.

## 9. Why the AI cannot extract the key, and what remains
At Level A (AI runs as your user, documented interfaces):
1. The key exists only in the vault ciphertext and, for one signature, in the GUI's memory. `ssh` gets a `.pub` file and an agent endpoint, never a key file.
2. The agent protocol has no message that returns private material. Add/remove/extensions are refused.
3. A signature does not reveal the key. Only parsed login or SSHSIG data is signed. Decryption is never offered. Consent and rate limits make timing attacks infeasible.
4. The MCP process is only a client. No CLI command prints a private key. Show/Copy are GUI-only behind Hello or passphrase re-entry (D6).
5. Self-approval is closed by P0.

**Residual risk while a grant is open:** the AI can *use* the key. With a grant it can sign in to that server as that user and do anything there (including adding its own key to `authorized_keys`), and push or sign commits as you. That is why the default is "Once", and grants are tied to key + host key + user, short, and use-counted.

**Honest limits:**
- A program running as your user can unseal the DPAPI session (`cmd_vault_seal.rs:14`), decrypt the vault and read every key. It can also drive the GUI through UI Automation (eframe has accesskit); Hello biometrics stop that, a plain click does not.
- Same-user code can read the clipboard during a Copy hold (`vault_clip.rs:49-56` only keeps it out of history and cloud sync).
- Strongest option: run AI tools under another Windows account, in a VM or container (v2: an extra SID in the pipe DACL). Later: hardware keys (`sk-*`).
- Stick plus vault passphrase gives every key. Rotate keys in that case.

UI note (Settings > Vault > SSH agent): "Apps that use your keys through SweepLoom never get the key itself. An app running as you could still try to read SweepLoom's files or memory. For the strongest protection, run AI tools under a separate Windows account."

## 10. Post-quantum note
- User-key signatures (RSA, Ed25519, ECDSA) only **authenticate**. Nothing recorded today can be decrypted later through them. Public keys are public, so a future quantum computer could forge your identity later. Plan to rotate once OpenSSH ships PQ user keys **verify**.
- Session confidentiality is the part exposed to harvest-now-decrypt-later. The protection is the key exchange: `mlkem768x25519-sha256` (ssh >= 9.9) or `sntrup761x25519-sha512` (>= 9.0).
- D7 transports: Git's ssh 10.3p1 (T2) offers ML-KEM by default. The in-box 9.5p2 (T1) offers no PQ method. The server must support it too. Many EC2 images run older sshd **verify per AMI**.
- SweepLoom prefers the PQ-capable client, reports `kex` and `post_quantum` from `vault_ssh_exec`, shows "Not post-quantum" in the key-use log, and offers "Require post-quantum" per key or globally (fail closed, opt-in). The raw agent path cannot see the kex, so the card cannot show it there.
- The agent channel is local IPC with no network crypto. The vault at rest is covered by 02-vault-v3.md and [03-drive-encryption.md](03-drive-encryption.md).

## 11. AWS (D8)
- EC2 key pairs (`.pem`) are RSA or Ed25519 SSH keys. R2 imports them and the agent covers them.
- The original file on disk defeats all of this. R2's flow offers to move it to the Recycle Bin and warns it stays readable until emptied.
- Windows-instance password decryption is RSA decryption. It is never offered to agents.
- **No `credential_process` with long-term keys.** It hands `AccessKeyId`/`SecretAccessKey` to the calling process, which the AI can run itself.
- Later (Phase 4): `sweeploom aws credential-process --profile <item>` asks via the card plus Hello, then runs `aws sts assume-role` or `get-session-token` as a **child of SweepLoom**. Default 15 min (`DurationSeconds=900`), cap 1 h, narrowed by a session policy stored in the item. MFA is typed by the person, never filled from the vault's TOTP.
- **Say clearly:** the long-term key sits in the child's environment for a moment, and a same-user process can read that. This only shrinks the exposure. The temporary credentials are usable until they expire. Steer people to IAM Identity Center or SSM / EC2 Instance Connect so no long-term key exists.

## 12. `vault_token` still returns plaintext in v1
"Use without seeing" covers SSH keys only. `vault_token` still returns the secret to the AI after approval. `docs/MCP.md` must say so. Approval for it goes through the P0 control pipe.

## 13. Audit log
- `<app_data>/vault-agent.log`, JSON lines, rotated at 1 MiB, 3 files, not synced to the stick.
- Line: `{"ts","ev":"list|ask|allow_once|grant|deny|timeout|sign|refuse|unbound|grant_end","key","fp","purpose","user","host_fp","host","ns","client":[...],"pid","grant","why","prev"}`. `prev` is the SHA-256 of the previous line.
- Never logged: signatures, signed data, session ids, key material.
- **Head in local state, not the vault.** The head hash is `HMAC-SHA-256(K_audit, head)` kept in a local state file, with `K_audit = HKDF(DEK, "sweeploom/ssh/v1/audit")`. It is updated on each append (or lock) without any vault write, so there is no revision churn or extra drive vault copies. The chain detects editing. A missing or mismatching head shows "log was changed". Deletion of the whole log and the head together is not detectable.

## 14. Change list
**New crate `crates/sweeploom-sshagent`** (no unsafe, std only, files under 300 lines). Deps: `ssh-key`, `sha2`, `subtle`, `zeroize`, `serde`, `serde_json`, `rand`/`getrandom`, `thiserror`. Use the `sha2` generation that `ssh-key` resolves to (0.11 if ssh-key 0.7) **verify**.
- `lib.rs` (`Server`, `KeySource`, `Approver`, `Event`), `wire.rs`, `msgs.rs`, `classify.rs`, `bind.rs`, `policy.rs`, `conn.rs`, `cygwin.rs`, `audit.rs`, `hostnames.rs` (known-host parsing with the label rules), `tests/` with captured OpenSSH sign blobs.

**`crates/sweeploom-oskit`:** `src/pipe.rs` (multi-instance server generalised from `pipe_sys.rs`, DACL builder, `client_pid`, `server_pid`, `image_of`, `parent_pid`, `current_sid`); `src/peer.rs`; `src/hello.rs` add `verify`; WER exclusion and `VirtualLock` helper; `Cargo.toml` features `pipe`, `ui`.

**`crates/sweeploom-vault`:** `consent.rs` (P0); read the public rows and decode the `StoredKey` for one item without exposing `Debug` (new `ssh_items.rs`); exports. Schema 3 itself is in 02-vault-v3.md.

**`crates/sweeploom-cli`:** `mcp.rs:101-114` two tools; new `mcp_ssh.rs`, `mcp_ssh_tests.rs`, `cmd_ssh.rs`, `ssh_exec.rs` (binary discovery, args, `-E` log parse), `control.rs` (control-pipe client); `surface.rs` rows and test; `cmd_vault.rs` approve (P0).

**`apps/sweeploom-gui`:** `keyd/` (`mod.rs`, `host.rs`, `ask.rs`, `control.rs`, `events.rs`); `screens/vault_ssh_card.rs`, `vault_ssh_settings.rs`, `vault_key_use.rs`; tray item "Stop all key approvals" (`tray_menu.rs`); `PendingRow.process` filled from the control pipe client PID (`vault_api_more.rs:104`); shots with fake keys.

**Docs:** new `docs/SSH-AGENT.md`; update `docs/MCP.md` (tools, P0, `vault_token` plaintext note), `docs/CLI.md`, `docs/CLI-CLEAN.md`.

**Crates:** `ssh-key` (0.7.x if it exists and fits p256 0.14/rand_core 0.10, else 0.6.7), `subtle` 2.6, `windows` 0.61 with `Security_Credentials_UI`. Rejected: `ssh-agent-lib` (tokio). Not in the lock yet: `ssh-key`, `ssh-encoding`, `rsa`, `p384`, `ed25519-dalek`, `bcrypt-pbkdf`. RSA signing: check RUSTSEC-2023-0071 (Marvin) status in the chosen `rsa`. If not fixed, add a `deny.toml` ignore with the reason "local agent, consent-gated and rate-limited signing" **verify**.

## 15. Tests
- **Unit (all OS):** `wire` round-trips and 256 KiB+1 close; every refused type returns 5; `classify` on captured OpenSSH 9.5 and 10.3 login, hostbound and git SSHSIG blobs, random data gives `Unknown`; `bind` (good, flipped byte poisons, `is_forwarding` refused, session id mismatch refused); `policy` (expiry, use count, `hosts`, lock/sleep/edit revoke, denial backoff, 5-pending cap, unknown-server-once makes no grant); `cygwin` (exact file text, wrong secret closes, constant-time compare); `audit` (chain, rotation, no forbidden fields, HMAC head detects edit); `hostnames` (known_hosts names get the suffix, built-ins plain).
- **Leak canary:** plant RSA, Ed25519 and ECDSA keys. Run every MCP tool, every `sweeploom ssh` command and a full sign flow. No output, stderr, audit log, pending file, `ssh-agent.json` or temp file may contain PEM markers, any 24-char window of the key base64, or the raw scalar in hex. Also assert no decoded-key cache survives a signature.
- **P0 regression:** `vault approve` without a TTY or Hello fails; a hand-written `<id>.decision` releases nothing; `mcp.rs:181` keeps passing with an in-process approver.
- **MCP surface:** extend `published_mcp_surface` and the write-class test; `vault_ssh_exec` rejects `confirm` (like `mcp.rs:213-216`); a test checks `-F none` and the managed `UserKnownHostsFile` are always in the built command line.
- **Squatting:** pre-create the pipe name from another process; the agent must refuse to start and warn.
- **Windows integration** (`#[ignore]`, `SWEEPLOOM_SSH_IT=1`, test keys only): `ssh-add -L` lists keys, `ssh-add k` fails; `ssh-keygen -Y sign -U` then `verify` passes through System32 ssh (T1) and Git's ssh (T2); a login to a local `sshd` on `localhost:2222` checks the bound host key and `kex` parse.
- **GUI:** shots (login, git, unknown server, new server, known_hosts label); card delay test (as `vault_approvals.rs` tests); Hello stubbed behind a trait. Test keys are generated at test time to avoid push-protection hits.

## 16. Spike S1 and packages
**S1 (1 day, throwaway, sonnet medium):** Win32 ssh 9.5 with `SSH_AUTH_SOCK` / `IdentityAgent` pipe forms; MSYS Cygwin handshake against Git's ssh 10.3; `ssh-key` version, PPK and features; `UserConsentVerifier` from unpackaged egui, plus the PIN-via-SendInput test; whether `KeyCredentialManager` prompts on every call.

| Package | Content | Model |
|---|---|---|
| P0 | Close self-approval (01-phase0-consent.md) | opus high |
| A1 | `StoredKey` read side, `.pub` export (shared with R2) | sonnet medium |
| A2 | `sweeploom-sshagent` crate (~1,200 lines + tests) | sonnet high |
| A3 | Transports: oskit pipe, Cygwin TCP, Unix socket, peer PID, WER exclusion | sonnet high |
| A4 | GUI keyd, card, Hello, settings, key-use log, tray, lock events, shots | sonnet medium |
| A5 | MCP `vault_ssh_keys` / `vault_ssh_exec` with tickets; CLI `sweeploom ssh` | sonnet medium |
| A6 | Optional (Phase 4): AWS STS child (section 11) | sonnet medium |
| A7 | Optional (Phase 4): use-only wrap (KUK, note below) | opus high |
| A8 | Docs | haiku low |

Order (Phase 3 in README.md): S1, then A2 and A3 in parallel (A1 first, it is small), A4, A5, A8. Needs Phase 0 (P0) and Phase 2a (key import). Phase 4 (optional): A6, A7. Package names A1-A8 are this doc's own; 03 uses P1-P7, 04 uses K1-K8, 02 uses V1-V5.

**A7 note.** A7 seals SSH keys under a random KUK with its own passphrase and Hello slots, not under the DEK, so unsealing the DPAPI session no longer yields them. If A7 has a Hello slot it must be the Hello v2 (pepper) form and never be copied to drives. See [02-vault-v3.md](02-vault-v3.md) section 5 for slot formats.
