# Startup and Services workspace redesign

## Goal

Replace the raw system-inventory tables with two readable, efficient workspace screens. Preserve the real inventory collectors, exact process matching, shared-host attribution, search, grouping, sorting, details, process inspection, and file-location actions.

## Chosen approach

Use a hybrid overview plus compact table. Four summary cards provide orientation, a quiet toolbar contains search/group/refresh, and a virtualized table handles hundreds of entries. Details open in a bounded modal with explicit Overview and Resources tabs.

Alternatives considered:

- Card-only lists are visually stronger but inefficient for hundreds of services and make resource comparison difficult.
- A permanent master/detail pane avoids modal repetition but compresses the list at the minimum supported window size.

## Screen hierarchy

Each screen shows, in order:

1. Four 108 px summary tiles with short labels and meaningful totals, with enough vertical room for their supporting lines.
2. A compact toolbar with search, grouping, and refresh.
3. A short result caption and any real source warnings.
4. A compact virtualized table with subtle group headers and counts.

Startup tiles: total entries, enabled, running now, disabled. Service tiles: total services, running, stopped, automatic start. Counts describe the complete report; the result caption describes the filtered subset.

## Tables

Startup rows show a cleaned display title, a secondary description or source label, source/scope, state, CPU, memory, and disk throughput when width permits. Network totals move to details. Raw commands and source IDs never appear in the primary row.

Service rows show display name, internal service name, status, start type/PID, CPU, memory, and disk throughput when width permits. Shared-host metrics retain their host-total explanation and are never summed per service.

Rows use clear hover and selection feedback and open details on click. Groups include their entry count. Narrow layouts drop secondary resource columns rather than overflowing.

## Details

Both detail windows use the item's readable name as the title, with status/source chips and a short read-only note. Two tabs separate concerns:

- Overview: description, identity, source/start metadata, dependencies, executable, and command. Long values wrap inside the content width; raw IDs do not control the window title.
- Resources: CPU, memory, disk, observed network totals, and GPU when available. Shared service hosts retain the explicit host-total caveat.

The modal is constrained to the viewport, scrolls internally when needed, and keeps process/file actions at the bottom. No new mutation controls are introduced.

## Implementation boundaries

- `inventory_view.rs`: shared summary tiles, group headers, compact resource cells, detail tabs, and bounded field layouts.
- `startup.rs` and `services.rs`: screen-specific summaries, filtering captions, and table columns.
- `startup_detail.rs` and `service_detail.rs`: the two-tab detail presentation.
- Row collectors and inventory crates remain unchanged unless a presentation-only display-name helper is needed.

## Error and empty states

Loading and empty states retain their current wording and remaining-height behavior. Source warnings remain visible without replacing valid cached data. Missing metrics show an em dash; unavailable descriptions and commands say so plainly. No values are fabricated.

## Verification

Add headless checks for summary content, group counts, compact table content, detail tabs, and narrow/wide layout fit. Preserve existing row, cache, navigation, and collector tests. Run formatting, targeted tests, Clippy, the complete workspace suite, and a release build. Inspect live Startup and Services windows, including details and narrow layout, before publishing.
