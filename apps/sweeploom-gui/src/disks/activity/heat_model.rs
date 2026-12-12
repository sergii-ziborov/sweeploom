//! The heatmap's grids: hour of day by day. Pure.
//!
//! Hour records are cut at UTC hours (the minute and hour rings are keyed by unix time), so in a zone
//! that is not a whole number of hours from UTC a cell's label is its start rounded down; no data
//! is lost or invented.

use std::collections::BTreeMap;

use eframe::egui::Rect;
use sweeploom_disks::activity::DiskPoint;

use super::series::{FLAG_NO_LOAD, Rings};
use super::timefmt::{DAYS, day_of, hour_of, short_day, weekday};
use crate::widgets::cells::{self, CellFill};

/// Rows of the grid: days.
pub(super) const ROWS: usize = 7;
/// Columns of the grid: hours.
pub(super) const COLS: usize = 24;
/// A cell with less coverage than this is blank.
pub(super) const BLANK_BELOW: f32 = 0.25;
/// A cell with less coverage than this gets the dotted border.
pub(super) const PARTIAL_BELOW: f32 = 0.75;
/// Weeks the typical week averages over.
const WEEKS: i64 = 4;

/// What the cells show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Real dates, the last seven days.
    #[default]
    Last7,
    /// The mean of each weekday and hour over up to four weeks.
    Typical,
}

/// What a cell's color means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Metric {
    /// Bytes read plus written, square-root scaled.
    #[default]
    Bytes,
    /// Mean busy share.
    Busy,
}

/// One hour of one or more disks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Cell {
    /// Unix seconds of the hour (UTC hour start; the first sample's for a typical cell).
    pub start: u32,
    /// Bytes read.
    pub read: f64,
    /// Bytes written.
    pub write: f64,
    /// Mean busy share of the busiest disk, 0 to 100; `None` where the platform gives none.
    pub busy: Option<f32>,
    /// Request-weighted response in ms.
    pub resp_ms: Option<f32>,
    /// Seconds SweepLoom saw this hour (mean over the samples of a typical cell).
    pub secs: f32,
    /// Hours averaged: 1 for a real hour.
    pub samples: u8,
}

impl Cell {
    /// Share of the hour SweepLoom saw, 0 to 1.
    pub(super) fn coverage(&self) -> f32 {
        (self.secs / 3600.0).clamp(0.0, 1.0)
    }

    /// Read plus written.
    pub(super) fn bytes(&self) -> f64 {
        self.read + self.write
    }
}

/// 7 rows of 24 cells, row-major; `None` is blank.
pub(super) struct Grid {
    /// The cells.
    pub cells: Vec<Option<Cell>>,
    /// Row labels.
    pub labels: Vec<String>,
    /// Local day number of each row (Last7 only).
    pub days: Vec<i64>,
    /// The current hour (`Last7` only).
    pub current: Option<(usize, usize)>,
    /// Typical-week grid.
    pub typical: bool,
}

impl Grid {
    /// The cell at a row and column.
    pub(super) fn at(&self, row: usize, col: usize) -> Option<&Cell> {
        self.cells.get(row * COLS + col)?.as_ref()
    }

    /// Largest byte count of any cell.
    pub(super) fn max_bytes(&self) -> f64 {
        self.cells
            .iter()
            .flatten()
            .map(Cell::bytes)
            .fold(0.0, f64::max)
    }
}

/// Every hour of the picked disks' hour rings, merged by hour start.
fn merged(rings: &[&Rings]) -> BTreeMap<u32, Cell> {
    let mut out: BTreeMap<u32, (Cell, f64, f64)> = BTreeMap::new();
    for ring in rings {
        for p in ring.hour.iter().filter(|p| p.secs > 0) {
            let entry = out.entry(p.at).or_insert_with(|| {
                (
                    Cell {
                        start: p.at,
                        samples: 1,
                        ..Cell::default()
                    },
                    0.0,
                    0.0,
                )
            });
            add_point(entry, p);
        }
    }
    out.into_iter()
        .map(|(at, (mut cell, sum, requests))| {
            cell.resp_ms = (requests > 0.0).then(|| (sum / requests / 1000.0) as f32);
            (at, cell)
        })
        .collect()
}

fn add_point(entry: &mut (Cell, f64, f64), p: &DiskPoint) {
    let cell = &mut entry.0;
    cell.read += p.read as f64;
    cell.write += p.write as f64;
    cell.secs = cell.secs.max(f32::from(p.secs));
    if p.flags & FLAG_NO_LOAD == 0 {
        let busy = f32::from(p.busy_permille) / 10.0;
        cell.busy = Some(cell.busy.map_or(busy, |b| b.max(busy)));
    }
    entry.1 += f64::from(p.resp_us) * f64::from(p.requests);
    entry.2 += f64::from(p.requests);
}

/// The last seven local days, newest at the bottom; the current hour is marked.
pub(super) fn last7(rings: &[&Rings], now: u32, offset: i64) -> Grid {
    let today = day_of(i64::from(now), offset);
    let mut cells = vec![None; ROWS * COLS];
    for (at, cell) in merged(rings) {
        let back = today - day_of(i64::from(at), offset);
        if !(0..ROWS as i64).contains(&back) || at > now {
            continue;
        }
        let row = ROWS - 1 - back as usize;
        cells[row * COLS + hour_of(i64::from(at), offset)] = Some(cell);
    }
    Grid {
        cells,
        labels: (0..ROWS as i64).map(|r| short_day(today - 6 + r)).collect(),
        days: (0..ROWS as i64).map(|r| today - 6 + r).collect(),
        current: Some((ROWS - 1, hour_of(i64::from(now), offset))),
        typical: false,
    }
}

/// The mean of each weekday (Monday first) and hour over the last four weeks. A slot needs at
/// least two hours with 25 % coverage or more.
pub(super) fn typical(rings: &[&Rings], now: u32, offset: i64) -> Grid {
    let today = day_of(i64::from(now), offset);
    let mut slots: Vec<Vec<Cell>> = vec![Vec::new(); ROWS * COLS];
    for (at, cell) in merged(rings) {
        let day = day_of(i64::from(at), offset);
        if cell.coverage() < BLANK_BELOW || today - day >= WEEKS * 7 || at > now {
            continue;
        }
        slots[weekday(day) * COLS + hour_of(i64::from(at), offset)].push(cell);
    }
    Grid {
        cells: slots.iter().map(|s| mean(s)).collect(),
        labels: DAYS.iter().map(|d| (*d).to_owned()).collect(),
        days: Vec::new(),
        current: None,
        typical: true,
    }
}

fn mean(samples: &[Cell]) -> Option<Cell> {
    if samples.len() < 2 {
        return None;
    }
    let n = samples.len() as f64;
    let avg = |of: fn(&Cell) -> f64| samples.iter().map(of).sum::<f64>() / n;
    let opt = |of: fn(&Cell) -> Option<f32>| {
        let known: Vec<f32> = samples.iter().filter_map(of).collect();
        (!known.is_empty()).then(|| known.iter().sum::<f32>() / known.len() as f32)
    };
    Some(Cell {
        start: samples[0].start,
        read: avg(|c| c.read),
        write: avg(|c| c.write),
        busy: opt(|c| c.busy),
        resp_ms: opt(|c| c.resp_ms),
        secs: (avg(|c| f64::from(c.secs))) as f32,
        samples: u8::try_from(samples.len()).unwrap_or(u8::MAX),
    })
}

/// How a cell is drawn: blank, whole, or with the dotted border of a partly seen hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Under a quarter of the hour was seen.
    Blank,
    /// A quarter to three quarters.
    Partial,
    /// More than three quarters.
    Full,
}

/// Blank, partial or full by coverage.
pub(super) fn kind(cell: Option<&Cell>) -> Kind {
    match cell.map(Cell::coverage) {
        Some(c) if c >= PARTIAL_BELOW => Kind::Full,
        Some(c) if c >= BLANK_BELOW => Kind::Partial,
        _ => Kind::Blank,
    }
}

/// The color step of a cell: bytes on a square-root scale against `max`, busy on the load scale.
pub(super) fn fill(cell: Option<&Cell>, metric: Metric, max_bytes: f64) -> CellFill {
    let Some(cell) = cell.filter(|c| kind(Some(c)) != Kind::Blank) else {
        return CellFill::None;
    };
    match metric {
        Metric::Bytes => {
            let step = cells::ramp_step(Some(cell.bytes().sqrt() as f32), max_bytes.sqrt() as f32);
            step.map_or(CellFill::None, CellFill::Step)
        }
        Metric::Busy => cell
            .busy
            .map_or(CellFill::Hatch, |b| CellFill::Load(cells::load_step(b))),
    }
}

/// Where cell `(row, col)` sits in `area`, with `gap` between cells and `label` points of row labels
/// on the left.
pub(super) fn cell_rect(area: Rect, label: f32, gap: f32, row: usize, col: usize) -> Rect {
    let w = (area.width() - label) / COLS as f32;
    let h = area.height() / ROWS as f32;
    let min = area.min + eframe::egui::vec2(label + col as f32 * w, row as f32 * h);
    Rect::from_min_size(min, eframe::egui::vec2(w - gap, h - gap))
}

#[cfg(test)]
#[path = "heat_tests.rs"]
mod tests;
