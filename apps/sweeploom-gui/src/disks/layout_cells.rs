//! The Layout map's cells: grid geometry, per-cell coverage and the painted list. Owner: D3.
//!
//! The analysis hands over 16,384 occupancy bins; the grid re-bins them to however many cells
//! the card has room for. Files sampled by the map job are laid over the base layer: a cell
//! takes the class that covers most of it, if that class covers at least 1 % of it, Easy
//! before Review on a tie. A cell holding an extent of a file in more than 8 fragments is
//! outlined. The painted list is rebuilt only when something it depends on changes.

use std::sync::Arc;

use eframe::egui::{Color32, Pos2, Rect, Ui, pos2, vec2};
use sweeploom_disks::clusters::{cells_of_run, rebin};
use sweeploom_disks::{ClusterMap, Run, SpaceClass};

use crate::disks::colors;
use crate::theme::{self, Tone};
use crate::widgets::cells::CellFill;
use crate::widgets::fit::Tier;

/// Fragments above which a file is drawn as fragmented.
pub(in crate::disks) const FRAGMENTED: u32 = 8;

/// Which layers of the map are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::disks) struct Overlays {
    /// Used and free space (the base layer).
    pub used: bool,
    /// Files that are easy to delete.
    pub easy: bool,
    /// Files to review first.
    pub review: bool,
    /// Outlines on cells that hold a fragmented file (hard disks only).
    pub frag: bool,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            used: true,
            easy: true,
            review: true,
            frag: true,
        }
    }
}

/// Cell and gap size in points: 9 + 1, or 7 + 1 on a short page.
pub(in crate::disks) const fn cell_size(tier: Tier) -> (f32, f32) {
    match tier {
        Tier::Tight => (7.0, 1.0),
        _ => (9.0, 1.0),
    }
}

/// How many columns and rows of `cell` points with a `gap` between them fit in `rect`.
pub(in crate::disks) fn grid(rect: Rect, cell: f32, gap: f32) -> (usize, usize) {
    let fit = |len: f32| (((len + gap) / (cell + gap)).floor() as usize).max(1);
    (fit(rect.width()), fit(rect.height()))
}

/// Where cell `index` of a grid with `cols` columns sits, from the grid's top-left corner.
pub(in crate::disks) fn cell_rect(
    origin: Pos2,
    cols: usize,
    index: usize,
    cell: f32,
    gap: f32,
) -> Rect {
    let (col, row) = (index % cols, index / cols);
    let step = cell + gap;
    Rect::from_min_size(
        pos2(origin.x + col as f32 * step, origin.y + row as f32 * step),
        vec2(cell, cell),
    )
}

/// The cell under `pos`, if there is one.
pub(in crate::disks) fn cell_at(
    origin: Pos2,
    (cols, rows): (usize, usize),
    pos: Pos2,
    cell: f32,
    gap: f32,
) -> Option<usize> {
    let step = cell + gap;
    let (dx, dy) = (pos.x - origin.x, pos.y - origin.y);
    if dx < 0.0 || dy < 0.0 {
        return None;
    }
    let (col, row) = ((dx / step) as usize, (dy / step) as usize);
    (col < cols && row < rows).then_some(row * cols + col)
}

/// Clusters of each class in every cell, and which cells hold a fragmented file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::disks) struct Coverage {
    pub easy: Vec<u64>,
    pub review: Vec<u64>,
    pub frag: Vec<bool>,
}

/// Clusters of `run` that fall inside cell `cell` of `cells`.
fn overlap(run: Run, total: u64, cells: usize, cell: usize) -> u64 {
    let span = |index: usize| (index as u128 * u128::from(total) / cells as u128) as u64;
    let (from, to) = (span(cell), span(cell + 1));
    let (start, end) = (
        run.lcn.max(from),
        run.lcn.saturating_add(run.clusters).min(to),
    );
    end.saturating_sub(start)
}

/// Lay the sampled files over `cells` cells.
pub(in crate::disks) fn coverage(map: &ClusterMap, cells: usize) -> Coverage {
    let mut out = Coverage {
        easy: vec![0; cells],
        review: vec![0; cells],
        frag: vec![false; cells],
    };
    for file in &map.files {
        let many = file.fragments > FRAGMENTED;
        for run in &file.runs {
            for cell in cells_of_run(*run, map.total_clusters, cells) {
                let got = overlap(*run, map.total_clusters, cells, cell);
                match file.class {
                    SpaceClass::Easy => out.easy[cell] += got,
                    SpaceClass::Review => out.review[cell] += got,
                    _ => {}
                }
                out.frag[cell] |= many && got > 0;
            }
        }
    }
    out
}

/// The class a cell is painted in: the one with most clusters, if it covers 1 % of the cell.
/// Easy wins a tie.
pub(in crate::disks) fn cell_class(
    cov: &Coverage,
    cell: usize,
    per_cell: u64,
    on: &Overlays,
) -> Option<SpaceClass> {
    let need = (per_cell / 100).max(1);
    let easy = if on.easy { cov.easy[cell] } else { 0 };
    let review = if on.review { cov.review[cell] } else { 0 };
    if easy >= need && easy >= review {
        Some(SpaceClass::Easy)
    } else if review >= need {
        Some(SpaceClass::Review)
    } else {
        None
    }
}

/// What a built list depends on.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::disks) struct CellKey {
    pub area: [i32; 2],
    pub cell: i32,
    pub overlays: Overlays,
    pub taken_ms: u64,
    pub files: usize,
    pub bins: bool,
    pub dark: bool,
    pub cyber: bool,
    pub volume: String,
}

/// The painted cells and the outlines, ready to draw.
#[derive(Clone)]
pub(in crate::disks) struct CellCache {
    pub key: CellKey,
    pub origin: Pos2,
    pub cells: Arc<Vec<(Rect, CellFill)>>,
    pub frag: Arc<Vec<Rect>>,
    pub occupancy: Arc<Vec<u8>>,
    pub coverage: Arc<Coverage>,
}

/// Build the list for `cells` cells starting at `origin`.
pub(in crate::disks) fn build(
    ui: &Ui,
    map: &ClusterMap,
    on: &Overlays,
    dims: (usize, usize),
    origin: Pos2,
    (cell, gap): (f32, f32),
    key: CellKey,
) -> CellCache {
    let count = dims.0 * dims.1;
    let occupancy = match (&map.bins, on.used) {
        (Some(bins), true) => rebin(bins, count),
        _ => Vec::new(),
    };
    let cov = coverage(map, count);
    let per_cell = (map.total_clusters / count.max(1) as u64).max(1);
    let (inset, slate) = (theme::inset(ui), theme::series_rest(ui));
    let mut cells = Vec::with_capacity(count);
    let mut frag = Vec::new();
    for index in 0..count {
        let rect = cell_rect(origin, dims.0, index, cell, gap);
        let fill = match cell_class(&cov, index, per_cell, on) {
            Some(class) => CellFill::Color(colors::class_fill(ui, &class)),
            None => match occupancy.get(index) {
                Some(&used) => CellFill::Color(theme::lerp(inset, slate, f32::from(used) / 255.0)),
                None => CellFill::None,
            },
        };
        cells.push((rect, fill));
        if on.frag && cov.frag[index] {
            frag.push(rect);
        }
    }
    CellCache {
        key,
        origin,
        cells: Arc::new(cells),
        frag: Arc::new(frag),
        occupancy: Arc::new(occupancy),
        coverage: Arc::new(cov),
    }
}

/// Paint the base layer, the class colors and the outlines of fragmented files.
pub(in crate::disks) fn paint(ui: &Ui, cache: &CellCache, dotted: bool) {
    let dot = theme::border_strong(ui).gamma_multiply(0.3);
    for (rect, fill) in cache.cells.iter() {
        crate::widgets::cells::paint_cell(ui, *rect, *fill);
        if dotted && *fill == CellFill::None {
            ui.painter().circle_filled(rect.center(), 0.6, dot);
        }
    }
    let warn: Color32 = theme::tone(ui, Tone::Warn);
    for rect in cache.frag.iter() {
        ui.painter().rect_stroke(
            *rect,
            1.0,
            eframe::egui::Stroke::new(1.0_f32, warn),
            eframe::egui::StrokeKind::Inside,
        );
    }
}
