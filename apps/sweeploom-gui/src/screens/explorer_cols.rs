//! Which Explorer columns fit, and the rows each filter shows.

use super::explorer_filter::Filter;
use super::explorer_flat::filtered_lines;
use super::explorer_rows::{self, Lines};
use crate::app::SweepLoomApp;
use crate::scan_history::Source;

/// Table width below which Files, then Change are left out, and Kind turns narrow.
const DROP_FILES: f32 = 880.0;
const DROP_CHANGE: f32 = 780.0;
const NARROW_KIND: f32 = 700.0;

/// Which optional columns fit.
#[derive(Clone, Copy)]
pub(super) struct Cols {
    pub change: bool,
    /// Kind is always there; it gets narrow when the table does.
    pub kind_width: f32,
    pub safety: bool,
    pub files: bool,
}

/// `checked`: some row in view has a Safety verdict. Until one does, the column would say
/// "Not checked" on every row, so it is left out.
pub(super) fn columns(app: &SweepLoomApp, filter: Filter, width: f32, checked: bool) -> Cols {
    Cols {
        change: width >= DROP_CHANGE && comparable(app),
        kind_width: if width >= NARROW_KIND { 170.0 } else { 112.0 },
        safety: filter == Filter::BuildOutput && checked,
        files: width >= DROP_FILES,
    }
}

/// True when the review holds a verdict for at least one of these rows.
pub(crate) fn any_checked(app: &SweepLoomApp, rows: &[super::explorer_rows::Line]) -> bool {
    let reviewed: std::collections::HashSet<&std::path::Path> = app
        .review
        .iter()
        .map(|row| row.candidate.path.as_path())
        .collect();
    rows.iter()
        .any(|line| reviewed.contains(line.path.as_path()))
}

/// Some earlier scan of the shown root can be compared with this one.
fn comparable(app: &SweepLoomApp) -> bool {
    let (Some(report), Some(at)) = (&app.inventory, app.inventory_at) else {
        return false;
    };
    app.scan_history
        .get(Source::Explorer, &report.root)
        .is_some_and(|series| {
            series
                .points
                .partition_point(|point| point.at <= at + 5_000)
                >= 2
        })
}

/// The rows of `filter`, sorted by the current sort.
pub(crate) fn lines(app: &SweepLoomApp, filter: Filter) -> Lines {
    let empty = Lines {
        rows: Vec::new(),
        truncated: false,
    };
    let Some(report) = &app.inventory else {
        return empty;
    };
    // The Change sort reads the same point the cell shows: the one of the scan on screen.
    let delta = |path: &std::path::Path| {
        app.scan_history
            .get(Source::Explorer, path)
            .and_then(|series| series.delta_at(app.inventory_at))
            .map_or(0, |(change, _)| change)
    };
    let index = app.native_cleanup.index();
    let kind = |node: &sweeploom_storage::DirectoryNode| {
        index.map_or_else(String::new, |index| {
            super::explorer_filter::kind_label(node, &index.ctx(report))
        })
    };
    let keys = explorer_rows::Keys {
        delta: &delta,
        kind: &kind,
    };
    let (sort, open) = (app.sorts.explorer, &app.expanded_explorer);
    if filter == Filter::All {
        let root = app
            .explorer_folder
            .as_deref()
            .and_then(|path| super::disk_map_layout::find(&report.tree, path))
            .unwrap_or(&report.tree);
        return explorer_rows::tree_lines(root, sort, open, keys);
    }
    match app
        .native_cleanup
        .index()
        .and_then(|index| index.matches.get(&filter))
    {
        Some(matches) => filtered_lines(report, matches, sort, open, keys),
        None => empty,
    }
}
