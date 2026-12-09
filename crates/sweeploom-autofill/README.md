# sweeploom-autofill

Quick Fill building blocks for SweepLoom: capture the foreground window and
type a login into it, KeePass-style. No UI, no vault access.

Windows only for now. On other systems `foreground()` returns `None` and
`fill()` returns `FillError::Unsupported`.

## API

- `foreground() -> Option<Window>`: handle, pid, exe file name and title of the
  window in front, captured with `GetForegroundWindow`.
- `match_score(rules, &Target) -> u32`: how well a login's "used in" rules fit
  a window (and the page URL when it is a browser). `0` means no match.
  Rules: `app:NAME`, `site:HOST` (host or subdomain), `title:TEXT`, or a bare
  word (host, then exe, then title).
- `suggest_rule(&Target) -> String`: the rule worth remembering.
- `parse_sequence(text) -> Result<Vec<Step>, String>`: the auto-type language
  `{USERNAME}`, `{PASSWORD}`, `{TAB}`, `{ENTER}`, `{DELAY n}`, `{{}`, `{}}`.
  `DEFAULT_SEQUENCE` is `{USERNAME}{TAB}{PASSWORD}`.
- `fill(FillRequest) -> Result<(), FillError>`: blocking, for a worker thread.
  Waits for modifier keys to be released, brings the target forward, and
  re-checks before every step that the target is still in front, still owned
  by `FillRequest.pid` and, if `title` is set, still shows that title. It types with
  `SendInput` Unicode events and zeroes its input buffers afterwards.
- `elevated_mismatch(pid) -> bool`: the target runs as administrator and this
  process does not, so Windows will drop the keystrokes.
- `trim_memory()`: flush this process' working set; call it when going idle.

## Safety

The crate overrides the workspace `unsafe_code = "forbid"` like
`sweeploom-network`. Every `unsafe` block is small and carries a `SAFETY`
comment. Secrets are `Zeroizing` and `Debug` output redacts them.
