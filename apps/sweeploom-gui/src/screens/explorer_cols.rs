//! Which Explorer columns fit, and the rows each filter shows.

use super::explorer_filter::Filter;
use super::explorer_flat::filtered_lines;
use super::explorer_rows::{self, Lines};
use crate::app::SweepLoomApp;
use crate::scan_history::Source;

/// Table width below which Files, then Change, and last Kind are left out.
const DROP_FILES: f32 = 880.0;
const DROP_CHANGE: f32 = 780.0;
const DROP_KIND: f32 = 700.0;

/// Which optional columns fit.
#[derive(Clone, Copy)]
pub(super) struct Cols {
    pub change: bool,
    pub kind: bool,
    pub safety: bool,
    pub files: bool,
}

pub(super) fn columns(app: &SweepLoomApp, filter: Filter, width: f32) -> Cols {
    Cols {
        change: width >= DROP_CHANGE && comparable(app),
        kind: width >= DROP_KIND,
        safety: filter == Filter::BuildOutput,
        files: width >= DROP_FILES,
    }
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
    let delta = |path: &std::path::Path| {
        app.scan_history
            .get(Source::Explorer, path)
            .and_then(|series| series.delta())
            .map_or(0, |(change, _)| change)
    };
    let (sort, open) = (app.sorts.explorer, &app.expanded_explorer);
    if filter == Filter::All {
        return explorer_rows::tree_lines(&report.tree, sort, open, &delta);
    }
    match app
        .native_cleanup
        .index()
        .and_then(|index| index.matches.get(&filter))
    {
        Some(matches) => filtered_lines(report, matches, sort, open, &delta),
        None => empty,
    }
}
