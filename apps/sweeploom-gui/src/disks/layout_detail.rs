//! Layout tab: the detail strip under the map. Owner: D3.
//!
//! Hover or click a cell and the strip names its clusters, how full it is and the two files
//! with the most clusters in it. With nothing under the pointer it is the legend.

use eframe::egui::{self, Align, Layout, Rect, RichText};
use sweeploom_disks::clusters::cells_of_run;
use sweeploom_disks::{ClusterMap, SpaceClass};

use super::cells::{CellCache, FRAGMENTED};
use crate::disks::colors;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::{fixed_card, thousands};
use crate::theme::{self, Tone};
use crate::widgets::{self, Segment};

/// Height of the strip.
pub(super) const HEIGHT: f32 = 76.0;
/// Files listed for a cell.
const FILES: usize = 2;

/// `173.9 M`, `12.3 K` or the plain number.
pub(super) fn short_count(value: u64) -> String {
    match value {
        1_000_000.. => format!("{:.1} M", value as f64 / 1e6),
        1_000.. => format!("{:.1} K", value as f64 / 1e3),
        _ => value.to_string(),
    }
}

/// The files with the most clusters inside cell `cell` of `cells`: `(file index, clusters)`.
pub(super) fn top_files(
    map: &ClusterMap,
    cells: usize,
    cell: usize,
    take: usize,
) -> Vec<(usize, u64)> {
    let span =
        |index: usize| (index as u128 * u128::from(map.total_clusters) / cells as u128) as u64;
    let (from, to) = (span(cell), span(cell + 1));
    let mut found: Vec<(usize, u64)> = map
        .files
        .iter()
        .enumerate()
        .filter_map(|(at, file)| {
            let got: u64 = file
                .runs
                .iter()
                .map(|run| {
                    let end = run.lcn.saturating_add(run.clusters).min(to);
                    end.saturating_sub(run.lcn.max(from))
                })
                .sum();
            (got > 0).then_some((at, got))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    found.truncate(take);
    found
}

/// Every cell a file touches, for the pulse when its row is hovered.
pub(super) fn file_cells(map: &ClusterMap, file: usize, cells: usize) -> Vec<usize> {
    let mut out: Vec<usize> = map.files[file]
        .runs
        .iter()
        .flat_map(|run| cells_of_run(*run, map.total_clusters, cells))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// What the strip shows and reports.
pub(super) struct Strip<'a> {
    pub map: &'a ClusterMap,
    pub cache: &'a CellCache,
    pub cells: usize,
    /// The hovered cell, else the selected one.
    pub active: Option<usize>,
    pub hdd: bool,
}

/// Draw the strip; the answer is the file whose row the pointer is on, for the pulse.
pub(super) fn show(ui: &mut egui::Ui, strip: &Strip<'_>, acts: &mut Vec<Act>) -> Option<usize> {
    let size = egui::vec2(ui.available_width(), HEIGHT);
    let mut hovered = None;
    fixed_card(ui, size, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        match strip.active {
            Some(cell) => hovered = cell_lines(ui, strip, cell, acts),
            None => legend(ui, strip),
        }
    });
    hovered
}

fn cell_lines(
    ui: &mut egui::Ui,
    strip: &Strip<'_>,
    cell: usize,
    acts: &mut Vec<Act>,
) -> Option<usize> {
    let total = strip.map.total_clusters;
    let span = |index: usize| (index as u128 * u128::from(total) / strip.cells as u128) as u64;
    let mut head = format!(
        "Cell {} \u{b7} clusters {}\u{2013}{}",
        thousands(cell as u64 + 1),
        short_count(span(cell)),
        short_count(span(cell + 1))
    );
    if let Some(&used) = strip.cache.occupancy.get(cell) {
        head.push_str(&format!(" \u{b7} {:.0} % used", f32::from(used) / 2.55));
    }
    ui.label(RichText::new(head).strong().size(13.0));
    let files = top_files(strip.map, strip.cells, cell, FILES);
    if files.is_empty() {
        widgets::caption(ui, "No sampled file has clusters here.");
    }
    let mut over = None;
    for (at, _) in files {
        let file = &strip.map.files[at];
        let band = Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 18.0));
        widgets::row(ui, 18.0, |ui| {
            let tone = match file.class {
                SpaceClass::Easy => Tone::Ok,
                SpaceClass::Review => Tone::Caution,
                _ => Tone::Muted,
            };
            colors::class_pill(ui, &file.class);
            let name = crate::format::short_path(&file.path);
            let text = format!(
                "{name}  {} \u{b7} {} fragments",
                crate::format::format_bytes(file.bytes),
                thousands(u64::from(file.fragments))
            );
            let ink = if file.fragments > FRAGMENTED {
                theme::tone(ui, Tone::Warn)
            } else {
                theme::tone(ui, tone)
            };
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(ink)).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::link_chip(ui, "Reveal").clicked() {
                    acts.push(Act::Reveal(file.path.clone()));
                }
            });
        });
        if ui.rect_contains_pointer(band) {
            over = Some(at);
        }
    }
    over
}

fn legend(ui: &mut egui::Ui, strip: &Strip<'_>) {
    let item = |label: &str, color| Segment {
        label: label.to_owned(),
        value: 1.0,
        detail: String::new(),
        color,
    };
    let mut items = vec![
        item("Used", theme::series_rest(ui)),
        item("Free", theme::inset(ui)),
        item("Easy to delete", colors::class_fill(ui, &SpaceClass::Easy)),
        item("Review first", colors::class_fill(ui, &SpaceClass::Review)),
    ];
    if strip.hdd {
        items.push(item(
            "Fragmented file (outlined)",
            theme::tone(ui, Tone::Warn),
        ));
    }
    widgets::legend_line(ui, &items);
    let map = strip.map;
    let text = format!(
        "Hover a cell to see its files. {} of {} sampled files placed.",
        thousands(u64::from(map.sampled.saturating_sub(map.skipped))),
        thousands(u64::from(map.sampled))
    );
    widgets::caption(ui, text);
}
