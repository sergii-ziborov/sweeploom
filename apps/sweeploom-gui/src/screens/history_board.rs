//! Cached History table. A scroll frame reuses the last built rows.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::time::SystemTime;

use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot};
use sweeploom_history::{HistoryStore, peak_rss, spark_tail, summarize_rings};
use sweeploom_rewind::ProcTail;

use super::history_rows::{self, HistRow, Line};
use crate::sort::Sort;

#[derive(Clone, Copy, PartialEq, Eq)]
struct LinesKey {
    sort: Sort,
    expanded: u64,
}

/// One process's recorded tail at the moment shown.
pub(super) type Tails<'a> = &'a dyn Fn(ProcessKey) -> Option<&'a ProcTail>;

/// Inputs for one History frame. Rows rebuild only when the sample changes.
pub(super) struct View<'a> {
    /// Sample time. History is recorded with this stamp.
    pub captured: SystemTime,
    /// Processes from the current sample.
    pub processes: &'a [ProcessSnapshot],
    /// Observed rings.
    pub history: &'a HistoryStore,
    /// Live sessions used to title groups.
    pub sessions: &'a [LiveSession],
    /// Column sort.
    pub sort: Sort,
    /// Open group keys.
    pub expanded: &'a HashSet<String>,
    /// Rewound: the timeline's tails stand in for the observed rings, so
    /// processes that exited after the moment shown still have values.
    pub tails: Option<Tails<'a>>,
}

/// Rows and grouped lines for the History screen.
#[derive(Default)]
pub struct HistoryBoard {
    captured: Option<SystemTime>,
    /// Whether the cached rows came from timeline tails.
    tailed: bool,
    lines_key: Option<LinesKey>,
    rows: Vec<HistRow>,
    /// Grouped lines in the current sort.
    pub(super) lines: Vec<Line>,
    /// How many times the row list was rebuilt. Scroll frames must not bump this.
    pub(crate) row_builds: u32,
}

impl HistoryBoard {
    /// Rebuild rows only when `captured` changes. Sort and expanded groups reuse them.
    pub(super) fn ensure(&mut self, view: &View<'_>) {
        if self.captured != Some(view.captured) || self.tailed != view.tails.is_some() {
            self.rebuild_rows(view);
            self.captured = Some(view.captured);
            self.tailed = view.tails.is_some();
            self.lines_key = None;
        }
        let lines_key = LinesKey {
            sort: view.sort,
            expanded: set_fp(view.expanded),
        };
        if self.lines_key != Some(lines_key) {
            self.lines = history_rows::table_lines(
                &self.rows,
                view.sessions,
                view.processes,
                view.sort,
                view.expanded,
            );
            self.lines_key = Some(lines_key);
        }
    }

    fn rebuild_rows(&mut self, view: &View<'_>) {
        self.row_builds = self.row_builds.saturating_add(1);
        self.rows.clear();
        if let Some(tails) = view.tails {
            self.rows.extend(
                view.processes
                    .iter()
                    .map(|process| tail_row(process, tails)),
            );
            return;
        }
        for process in view.processes {
            let Some(hist) = view.history.get(process.key) else {
                continue;
            };
            if hist.fast.is_empty() {
                continue;
            }
            let cpu = summarize_rings(&hist.fast, &hist.slow);
            self.rows.push(HistRow {
                key: process.key,
                name: process.name.clone(),
                pid: process.pid,
                rss: process.rss_bytes,
                peak: peak_rss(&hist.fast),
                cpu: cpu.now,
                avg_5m: cpu.avg_5m,
                samples: hist.fast.len(),
                spark: spark_tail(&hist.fast, 40),
                session: process.session,
                exe: process.exe.clone(),
            });
        }
    }
}

/// A row from the timeline: values of the moment shown, from `procs`. A process
/// without a tail keeps the numbers of the sample and no history.
fn tail_row(process: &ProcessSnapshot, tails: Tails<'_>) -> HistRow {
    let tail = tails(process.key);
    HistRow {
        key: process.key,
        name: process.name.clone(),
        pid: process.pid,
        rss: process.rss_bytes,
        peak: tail.map_or(process.rss_bytes, |tail| tail.peak_rss),
        cpu: tail.map_or(process.cpu_percent, |tail| tail.cpu_now),
        avg_5m: tail.map(|tail| tail.avg_5m),
        samples: tail.map_or(0, |tail| tail.samples as usize),
        spark: tail.map_or_else(Vec::new, |tail| tail.spark.clone()),
        session: process.session,
        exe: process.exe.clone(),
    }
}

fn set_fp(items: &HashSet<String>) -> u64 {
    let mut hash = items.len() as u64;
    for item in items {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        item.hash(&mut hasher);
        hash ^= hasher.finish();
    }
    hash
}
