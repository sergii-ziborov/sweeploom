# Startup, Services and Vault State Retention

## Scope

Add two first-class WORKSPACE screens immediately after Browser: **Startup** and **Services**. Both are read-only diagnostic surfaces in this iteration. They use the existing live process samples, present detailed local metadata and never require a browser extension or an external description service.

Fix Vault's misleading first-run presentation and fragile session restoration. A configured or unlocked vault must not appear forgotten because its background load has not finished or because a local session-file read failed transiently. Explicit locks, idle expiry, operating-system lock signals and key-drive removal continue to lock immediately.

Browser Pages keeps its existing behavior; the new screenshot concerns Vault, not Pages.

## Considered approaches

1. **Separate Startup and Services sidebar screens (chosen).** This matches the requested WORKSPACE hierarchy and gives each inventory the full results surface.
2. Additional Browser panes. This reuses Browser routing but hides operating-system functionality inside a browser-specific screen and contradicts the requested placement.
3. One combined System screen. This saves one sidebar row but makes unrelated inventories compete for space and complicates independent refresh.

For Vault, prefer explicit load/read states over a timeout that blindly preserves every missing session. A real missing session still means locked; an unavailable read must not be mistaken for a user lock.

## Navigation and screen state

`Nav::Startup` and `Nav::Services` follow `Nav::Browser` in `Nav::ALL`, use the WORKSPACE section and have their own icons, help text and routing. Both request full live samples while visible. The Store edition rule for Browser alone remains unchanged; the new OS inventories are hidden only where their platform edition cannot support them.

Each screen owns independent search, grouping, sorting, selection, refresh timestamp and last-good inventory. Switching screens does not clear either inventory. Entering the tray stops inventory refresh and drops live process data as before; cached metadata may be restored or re-read on return without persisting command lines or connection data.

## Startup

Show common automatic launch mechanisms rather than claiming to enumerate every conceivable Windows persistence mechanism:

- HKCU and HKLM `Run` / `RunOnce`, including available registry views;
- per-user and common Startup folders;
- Task Scheduler tasks with boot or logon triggers;
- existing LaunchAgents, freedesktop autostart and user systemd entries where the current cross-platform reader supports them.

Services are intentionally shown on their own screen, not duplicated as Startup rows.

The full-height virtualized table provides name, source/scope, state, program, PID, CPU, memory, disk and observed network activity where available. Search and sorting are stable. Grouping can switch between source and user/system scope. A row opens a detailed Inspector view containing the entry name, source location, trigger, redacted command, resolved executable, last-known state and linked-process resources. Where a running process is confidently matched, the existing process Inspector is available. File-location actions open only a known local entry or executable; no path is invented from a partial command.

States distinguish running, not running, disabled when the OS exposes that state, missing target and unreadable. An unreadable entry is never reported as disabled. PID reuse protection and normalized executable-path matching are required; a matching image name alone is insufficient.

## Services

Enumerate active and inactive Win32 services through the Service Control Manager. Read display name, short name, status, start type, process ID, executable/command, service account, dependencies and the Windows description. Access denied or unavailable metadata affects only the field involved.

The results surface supports search, stable sorting and grouping by running/stopped state or host process. Columns include service, status, start type, PID/host, CPU, memory, disk, network and GPU when the existing counters cover the host PID.

A service sharing `svchost.exe` or another host shows **host process total** resources. Never divide or attribute those counters to an individual hosted service, and never sum repeated host values into a machine total. A host-group presentation shows the shared process once and lists its hosted services beneath it.

The detailed view gives the original Windows description and, for a curated set of common system services, a local SweepLoom explanation of purpose and likely impact of stopping. The source of each description is identifiable. Unknown services display the metadata actually returned by Windows rather than a generated guess. Executable location alone is called a system location, not proof of a trusted publisher.

No start, stop, disable, delete or startup-change actions are included in this iteration.

## Background collection and failure behavior

Keep SCM, registry, shortcut and Task Scheduler reads off the UI thread. Reuse the existing service-host reader where practical; extract shared OS inventory code rather than maintaining two divergent SCM implementations. Use bounded results, stable source-derived identities and cached last-good data.

Service metadata refreshes more frequently than Startup metadata; process metrics continue at the existing live cadence. Manual refresh requests fresh metadata without resetting selection, grouping, sorting or scroll position. No additional always-on poller runs while the app is hidden.

Partial failure retains unaffected sources and labels missing data honestly. A source error is shown in a concise status line with the last successful refresh time. Empty results differ from unsupported platforms and read failures. Command lines are redacted before display and no inventory, traffic data or descriptions are sent externally.

## Vault state retention

Add an explicit initial loading state so `Create your vault` cannot render before the first folder/session load has completed. A load failure keeps any previously known folder and unlocked state visible where safe and offers a retry/error message instead of converting the screen to first run.

Distinguish these session outcomes:

- valid session: restore the unlocked UI and its deadline;
- definitively absent or expired session: locked;
- transient local session-file read/write unavailability: retain the last known UI state, retry later and do not interpret it as a user lock.

Propagate local I/O errors that the session wire reader currently collapses into `None`. Do not add a grace period to a definitively absent session and do not keep operating on data when the key itself cannot be opened. Explicit `lock_now`, idle expiry and drive/OS signals remain authoritative.

Persist the vault-folder pointer as part of successful create/unlock and surface pointer-save failures. Do not silently discard a previously typed/known folder after a failed reload. Preserve secret zeroization, redaction, auto-lock and capture-exclusion behavior.

## Verification

Add focused tests for:

- WORKSPACE order, labels, icons, routing and live-sample requirements;
- registry/startup/task parsing, source identity, redaction, executable matching and stable grouping/sorting;
- active/inactive service enumeration models, partial metadata and curated-description selection;
- shared-host resource labeling and the absence of double counting;
- nonblocking refresh, last-good retention, manual refresh and unsupported/error/empty states;
- full-height scrolling at default and 880 x 600 viewports, selection and clickable-row feedback;
- Vault's initial loading state, saved-folder restoration, transient-read retention, definitive lock, idle expiry and pointer-save failure;
- no secret or unredacted command persistence.

Run focused tests first, then formatting, strict Clippy, complete workspace tests and `git diff --check`. Exercise real Windows Startup and Services reads, shared-service hosts, search/group/details and scrolling. Recreate the Vault transition and confirm that an existing configuration never flashes first run. Build and launch the release executable, then publish `main` without co-authorship and report the exact commit and any live-verification limitation.
