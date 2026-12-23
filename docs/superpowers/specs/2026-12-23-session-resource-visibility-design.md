# Session resource visibility and network-flow design

## Goal

Make live resource use visible where users compare sessions, make network relationships visible immediately, and make the open-file and package views easier to read. Reuse existing samplers and histories; do not add another system-wide polling loop.

## Considered approaches

1. **Reuse current samples and views (chosen).** Derive session disk rates from consecutive process samples, network rates from `FlowHistory`, and GPU use from the existing host sampler. Surface the existing Sankey scene by default in the Inspector Network tab.
2. Add a second process-performance sampler. This could provide independent counters but would duplicate process walks, increase CPU use, and create timing disagreements between screens.
3. Show only machine-wide totals. This is cheaper but does not answer which session consumes disk, network, or GPU resources.

## Resource metrics

- Keep memory and CPU as the primary session metrics.
- Overview Heaviest sessions: add compact current CPU and disk-rate text to each session row. Disk rate is `(read_delta + write_delta) / elapsed_sample_seconds`, with separate read/write values in the tooltip. Do not display a cumulative byte delta as a rate.
- Sessions: add Disk, Network, and GPU columns after CPU. Disk shows the same session rate; Network shows current down/up rates aggregated from open flows owned by session members, or an honest unavailable marker when per-flow rates are unavailable; GPU sums per-process adapter utilization by matching member `ProcessKey` values to current snapshot PIDs.
- Enable existing GPU sampling while Sessions is visible as well as on Overview and in the GPU modal. Cache resource aggregates by the same sample key as the session board so scrolling does not recompute or reshuffle rows.
- Aggregated group rows sum their member-session values without matching a PID twice.
- Zero means measured zero; an em dash means unsupported, unavailable, or not warmed up. Tooltips explain the distinction and Windows per-flow permission limits.

## Sankey network view

- Keep the existing tested Sankey model, layout, hit testing, and flow history.
- A newly opened Inspector Network tab starts on the Sankey view. Rename the visible switch labels to `Sankey` and `Flows` so the feature is discoverable.
- Direct links to one flow or a filtered connection list explicitly select Flows and retain their selection/filter.
- The Sankey remains weighted by per-connection bytes when available and otherwise by connection count, with the existing explanation.

## Open-file tree and observed use

- Reduce visual noise: one clear folder hierarchy row, file indentation aligned with its parent, a single access badge, and secondary metadata instead of repeated pills.
- Keep read/write access distinct from activity: access describes how a handle was opened, not ongoing I/O.
- Track path observations once per completed open-files batch, not once per process that shares the path. A file row shows `seen N/M refreshes` and its latest access mode. This is explicitly observation frequency while the Inspector is open, not fabricated file-read frequency.
- Reset observation statistics for a new Inspector subject/scope. Do not perform metadata filesystem reads on the UI thread.

## Duplicate cleanup and package hierarchy

- Deduplicate identical installed-package rows by ecosystem, name, version, and source before drawing and counting them. Different versions and different sources remain visible intentionally.
- Indent package rows beneath ecosystem/source headers and align their cells; group rows remain visually distinct.
- In advisory details, suppress a leading description block that repeats the summary and collapse consecutive identical Markdown blocks. Preserve all distinct content, code, links, aliases, and metadata.

## Error handling and compatibility

- Existing unavailable/permission states remain in place. Missing GPU data, cold network rates, or a process that exited never turns into zero by assumption.
- No core telemetry schema change is required; all additions are derived UI state. Existing Windows, macOS, and Linux backends remain the source of truth.

## Verification

- Unit tests for elapsed-time disk rates, session network/GPU aggregation, grouped-row sums, and unavailable states.
- Tests that direct flow links still open the table while a fresh Network tab opens Sankey.
- Tests that open-file observation counts are per completed batch and shared paths are counted once.
- Tests for exact package-row deduplication and repeated advisory-text suppression.
- Run focused tests first, then the GUI test suite, formatting, Clippy, release build, and a fresh executable launch.
