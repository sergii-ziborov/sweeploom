# Safety model and classes

[README](../README.md) · [All docs](../README.md#documentation)

## Apply: plan → revalidate → execute → receipt

Apply is always `plan → revalidate → execute → receipt`. If you rebuilt
`target` after the plan, that row is skipped, not forced.

- **CLI:** `sweeploom clean .` is a dry run. `--apply` **is** consent
  ([CLI-CLEAN.md](CLI-CLEAN.md#8-clean--look-then---apply)).
- **MCP:** `apply_cleanup` needs `confirm: true`, sent only after the user
  agreed to the exact `ids` ([MCP-CHATS.md](MCP-CHATS.md)).
- **Desktop app:** cleanup goes through a confirmation; file cleanup
  revalidates live paths and metadata first
  ([CLEANUP.md](CLEANUP.md)).

Generated cleanup (`target/`, `node_modules/`, tool caches) is a
permanent delete of regenerable output (`"deletion": "PermanentGenerated"`).
In the desktop Cleanup screen, user data such as downloads, archives,
backups, and downloaded model files goes to the Trash instead; Trash can be
restored until you empty it, and its space stays occupied until then.
Docker objects, iOS Simulator devices, Ollama models, and Rust toolchains
are removed through their own native tools.

## Safety

- Recommendation never overrides a blocker.
- Apply: plan → revalidate → execute → receipt.
- Secrets / SQLite / History / `AGENTS.md` / `*.mdc` / `rules` are
  inspect-only.
- `park?` is advice. No `alwaysApply` writes.
- Live agents Keep. Attached MCP Keep. CLI/MCP do not terminate.
- Command lines redacted (`--token`, URI userinfo).
- Process key = `PID + start time`.
- `deny.toml` bans `tokio`, `hyper`, `reqwest`.

Only SAFE generated rows can be pre-selected (`[x]`) in a cleanup plan.
AI stores, History, secrets, user data, and live agents are never
pre-selected, and a pre-selected row still needs `--apply`,
`confirm: true`, or your confirmation in the app.

The desktop app is the only surface that can stop a process: you pick a
session, press **Terminate session**, and confirm. A graceful stop comes
first; force-kill is never automatic. A project with Git changes shows a
warning (stopping a session does not discard them). Browser trees cannot be
terminated from there.

## What the classes mean

`classify_name` uses the **leaf** only. It never opens the file.

| Leaf | Class | Clean? | Always-on tokens |
| --- | --- | --- | --- |
| `AGENTS.md`, `*.mdc`, `rules` | Context | no | `min(bytes/4, 8000)`; dirs `skills`/`plugins`/`rules` cap **4096** |
| `history.jsonl`, `projects`, `sessions` | History | no | **0** |
| `cache`, `tmp`, `CachedData` | Cache | yes | 0 |
| `.credentials.json`, `token.txt` | Secret | no | 0 |
| `*.sqlite`, `*.vscdb` | SQLite | no | 0 |
| `*.log`, `.last-cleanup` | Log | yes | 0 |
| `mcp.json`, `settings.json` | Settings | no | 0 |
| `password-reset.md`, `cachet.json` | Other | no | 0 |

Gold-store sum in tests: old History-as-prompt **965_000** tok vs now
**16_288**. Re-run: `cargo test -p sweeploom-ai bench_token_context_weight -- --nocapture`.

How a row reads in practice: [CLI.md](CLI.md#5-ai-stores--token-tax-not-delete-claude).

## MCP gate

```text
$ cargo test -p sweeploom mcp_apply_without_confirm_does_not_run -- --nocapture
```

`apply_cleanup({ confirm: false, ... })` → `ok=false`, `deleted=0`,
error contains `confirm=true`.

A bad agent that skips review gets this refusal; see
[Chat B](MCP-CHATS.md#chat-b--agent-tries-to-skip-review-must-fail).

## Vault approvals

`vault_token` and `vault_create_passkey` wait for a person. The SweepLoom
app is the only place that decision is made.

- The MCP server asks the app over the named pipe
  `\\.\pipe\sweeploom-keyd-<your SID>`. Only SYSTEM and your user can open
  it, and remote clients are refused. Before it sends anything, the MCP
  server checks that the pipe is served by `sweeploom-gui.exe` from the same
  folder as `sweeploom.exe`, running as your user. If the app is not running
  or the check fails, the tool answers
  `SweepLoom GUI not found; open it to approve`. Nothing falls back to files.
- Every request is bound to the requester's vault. The MCP call loads the
  unlocked session once and sends a binding: an HMAC-SHA256 over the
  request's id, operation, item name, site and account, keyed with a key
  derived from the session's data key (never the data key itself). An
  approval counts only if whoever approves recomputes the same binding with
  the vault it holds. After approval the call reads the secret with the same
  in-memory session; it reads the session file again only to check that the
  vault is still unlocked with the same key and folder, else it releases
  nothing. An app started on another data folder, or a session file swapped
  during the wait, cannot approve or change where the secret comes from.
- A release build of the app serves the pipe only when its data folder is the
  default Roaming `AppData` of this user plus `sweeploom`. The app asks the
  shell (`SHGetKnownFolderPath`, environment ignored) for both the Roaming
  `AppData` folder and the profile folder, and requires the first to be the
  second plus `AppData\Roaming` (compared case-insensitively, after
  canonicalisation). A data folder moved by the environment the app was
  started with (`SWEEPLOOM_APP_DATA`, `APPDATA`, `USERPROFILE`) gets a banner
  that says to start it without those changes, and no answers. A Roaming
  `AppData` that Windows itself redirects away from the profile gets a
  different banner and no answers either: the person cannot undo that by
  starting the app again. Debug builds (tests, tours) still serve it.
- **Managed PCs: AI approvals are off where Roaming `AppData` is
  redirected.** Folder redirection by Group Policy (Roaming `AppData` on a
  network share, common on managed PCs) or a registry change looks the same
  to the app as an attack that moves the folder, so a release build refuses
  the control pipe there and says so: "Roaming AppData on this PC is
  redirected ... AI approvals are off on this PC; use the vault in the app
  directly." MCP `vault_token` and `vault_create_passkey` then fail with
  `SweepLoom GUI not found; open it to approve`; the vault itself works in the
  app as usual. There is no setting to turn the check off.
- The data folder gate is defense in depth, not a
  boundary: the shell answer for Roaming `AppData` follows
  `HKCU\...\User Shell Folders`, which any process running as you can write,
  and such a process can also start the app with its own environment. The
  control that holds is the per-request vault binding above: an app on another
  vault cannot approve your requests.
- In the app: **Review**, wait one second, **Approve**. A request bound to
  another vault than the unlocked one says "This request came from another
  vault", Approve stays off, and approving it anyway denies it. Approve then
  asks Windows Hello. Only "no Hello here" (no device, not set up for you,
  or off by policy) lets a click approve, and the card says so: anything
  running as you can click this button. A busy Hello, an unknown state or an
  error after the prompt refuses this attempt; try again.
- The card and the Hello prompt show the operation, the item name, and for a
  passkey the site and account from their own fields of the request. The
  site must be a host name. The agent's free text is never shown, and a name
  such as `x for evil.com` cannot pass for the site.
- `sweeploom vault approve <id>` works only in a real terminal. It first
  prints the app's own record of the request (operation, item, site,
  requesting process, age) and asks `y/N`, then asks for the vault
  passphrase with no echo and sends it to the app. The app checks it
  against the unlocked vault and the request's binding against the vault it
  opened; a right passphrase for a request of another vault denies that
  request. `SWEEPLOOM_VAULT_PASSPHRASE` and `SWEEPLOOM_VAULT_SECRET` are
  ignored for `approve`.
- Anyone may run `sweeploom vault deny <id>`. It only removes access.
- `sweeploom vault pending` lists the app's rows. When the app cannot be
  reached it lists the files in `vault-pending/`, marked
  "unverified (from files; any program can write these)". A
  `<id>.decision` file approves nothing; it is ignored and deleted.
- Limits: 5 requests wait at most, each for 60 s. Three denials within 60 s
  for one program deny its requests without asking for 5 minutes.

Never put `SWEEPLOOM_VAULT_PASSPHRASE` in an agent's environment. An agent
that has the passphrase can unlock the vault by itself, with no approval.

**What this does not stop.** It closes the documented interfaces (the MCP
tools and the CLI). It is a policy boundary, not a crypto boundary: Windows
has no boundary between processes of one user. A program that runs as your
user can still decrypt the session file with DPAPI, read the app's memory,
click Approve through UI Automation, or replace the programs in the folder
where `sweeploom.exe` lives if it can write there. Windows Hello answers a
yes or no to a process of your user, so it is strong but not a proof.

After approval `vault_token` returns the token in plain text to the agent.
"Use without seeing" does not cover tokens yet.

The control pipe is Windows only in this version. On macOS and Linux the
two vault tools cannot be approved.

## Invariants

The engine-level invariants (independent Safety and Recommendation axes,
`PID + start time` keys, redaction, no LLM on the destructive path, no
default telemetry) are listed in [ARCHITECTURE.md](ARCHITECTURE.md).
