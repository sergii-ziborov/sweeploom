# Startup and Services UI Consistency Design

## Problem

The first redesign made Startup and Services structurally complete, but real data exposes two remaining problems:

1. Their visual language still differs from Overview, Network and the process Inspector. The small default `egui::Window` details are the largest mismatch.
2. Rows repeat low-value source descriptions and technical identifiers instead of helping the user recognize the application.

This pass is primarily a UI/UX consistency pass. Data presentation cleanup is included only where it improves recognition and scanning.

## Goals

- Make Startup and Services feel like native SweepLoom screens in dark, light and cyber themes.
- Reuse the existing Inspector surface, header language, tab bar, spacing, cards and action placement.
- Make rows readable at a glance with recognizable names, useful subtitles and clear interaction states.
- Preserve all current inventory collectors, process matching, search, sorting, grouping, refresh and read-only safety behavior.

## Non-goals

- No startup/service mutation controls.
- No new background metadata collector or executable-icon cache in this pass.
- No invented descriptions, publishers, trends or per-service resource attribution.
- No unrelated redesign of Browser, Network or the existing process Inspector.

## Screen layout

### Shared summary and toolbar

Keep the four summary tiles and use the same `tile_grid` presentation as Overview. Keep search, grouping and Refresh in one standard toolbar. The result caption remains secondary text and does not compete with the table.

### Inventory table

Use Network's row language rather than a standalone report style:

- The primary cell has a small existing SweepLoom brand/source mark, a readable title and a muted useful subtitle.
- The subtitle prefers a meaningful description. Generic source-generated text such as `Starts from HKCU\Run` is replaced by the executable file name or a compact location when available.
- Startup display names are normalized for presentation only: strip a trailing numeric task version and GUID, separate CamelCase boundaries, and use the final meaningful reverse-DNS component when appropriate. Raw names, source IDs and full commands remain in details and hover text.
- When Startup is grouped by Source, the secondary column shows Scope only. When grouped by Scope, it shows Source only. The group no longer repeats identical information in every row.
- Group bands show total and running counts. They are visually distinct from item rows and do not display fake metric values.
- Running and stopped/disabled states use the theme's existing status colors with a compact indicator. Missing metrics remain a muted em dash.
- Hover, selected and keyboard-focus states use the same inset/accent treatment as other interactive SweepLoom rows. A subtle chevron and pointer cursor communicate that the whole row opens details.
- Column widths favor the name on narrow screens; metrics remain aligned and Disk stays wide-only.

Services use the same treatment. Shared-host rows continue to identify host totals and never imply exclusive per-service consumption.

## Inspector-style details

Replace both default `egui::Window` implementations with one shared inventory-detail shell built from the existing Inspector primitives:

- `inspect::surface`, `inspect::backdrop`, `inspect::hairline` and `inspect::close_button`;
- the existing `widgets::tab_bar` and its accent underline;
- the existing brand mark renderer and theme tokens.

The shell uses the Inspector's proportions on wide screens and is constrained to the available content rect on small screens. It has a 64 px header, a full-width tab strip, a bounded scrolling body and a footer separated by a hairline. Escape, backdrop close and the standard close button behave like the process Inspector.

### Header

The header contains the application/source mark, readable display name, source or service identifier as a muted subtitle, and existing status/source/start-type chips. The close button is at the right. Long titles truncate instead of shifting the close button.

### Tabs

`Overview` and `Resources` use the same icon-plus-text tab pattern as the process Inspector. Tab state resets to Overview when another row is selected.

Overview contains:

- a description card only when meaningful text exists;
- Inspector-style label/value rows for source, scope, internal name, PID, account and dependencies as applicable;
- wrapped executable and command blocks with the existing reveal action;
- no raw identifier as the window title.

Resources contains the existing truthful CPU, memory, disk and network fields in standard cards/tiles. A service with a shared host keeps the prominent host-total explanation. A stopped or unmatched entry gets a clear empty state rather than zeroes.

The footer keeps `Open Process` / `Open Host Process` and the platform file-reveal action in the same position and style as Inspector actions.

## Architecture

- Extend `inventory_view.rs` with shared row presentation and an Inspector-style inventory modal shell.
- Keep `startup.rs` and `services.rs` responsible for screen-specific columns and summary data.
- Keep `startup_detail.rs` and `service_detail.rs` responsible only for their content models and tab bodies.
- Reuse Inspector primitives through their existing crate-visible exports; expose a primitive only if required, without coupling inventory details to process/session scope machinery.
- Add pure presentation helpers for Startup names and subtitles in `startup_rows.rs` so they are unit-testable.

## Error and edge behavior

- Missing executable, description, process or metrics retains an explicit honest fallback.
- Long paths, commands, names and descriptions wrap or truncate according to their location without hiding actions.
- Empty searches and collector warnings retain their current behavior.
- Switching grouping or sorting must not reset selection unless the selected row is filtered out.
- Small viewports retain independent table scrolling and bounded modal scrolling.

## Verification

- Unit tests for name normalization, generic-description detection, group counts and dynamic secondary-column labels.
- Render tests for both inventory screens, row selection, both detail tabs, shared-host wording and small/wide viewports.
- Screenshot-tour inspection in dark, light and cyber themes at normal size, plus dark and light narrow-size checks, including both detail types.
- `cargo fmt --all -- --check`, workspace Clippy with warnings denied, and the full workspace test suite.
- Build and launch the current release executable, verify its path, process ID and responsiveness, then publish `main` only after verification passes.
