//! Layout tab: the map card, its grid, hover, selection and the pulse of a hovered file. Owner: D3.

use eframe::egui::{self, Align, Id, Layout, Rect, RichText, Sense, pos2, vec2};
use sweeploom_disks::{ClusterMap, FsKind, Platform};

use super::{Overlays, cells, detail};
use crate::app::SweepLoomApp;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::{self, VolRef};
use crate::theme;
use crate::widgets;
use crate::widgets::fit::Tier;

/// What the map card drew, for the strip under it.
pub(super) struct Drawn {
    pub cache: cells::CellCache,
    pub cells: usize,
    pub hover: Option<usize>,
}

fn centered(ui: &egui::Ui, rect: Rect, text: &str) {
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        theme::muted(ui),
    );
}

pub(super) fn map_card(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    found: &VolRef<'_>,
    map: Option<&ClusterMap>,
    (on, tier): (&Overlays, Tier),
    acts: &mut Vec<Act>,
) -> Option<Drawn> {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(theme::RADIUS_LG),
        theme::card_fill(ui),
        theme::card_stroke(ui),
        egui::StrokeKind::Inside,
    );
    let snapshot = app.disks.data.snapshot();
    let windows = snapshot.is_some_and(|s| s.host.platform == Platform::Windows);
    if view_state::store(app) || !windows || found.volume.fs == FsKind::Refs {
        centered(
            ui,
            rect,
            "The physical map needs an NTFS volume on Windows.",
        );
        return None;
    }
    let Some(map) = map else {
        let busy = app.disks.data.job().is_some();
        let text = if busy {
            "Placing files\u{2026}"
        } else {
            "Press Map files to place files on the map."
        };
        centered(ui, rect, text);
        return None;
    };
    let mut inner = rect.shrink(10.0);
    if map.bins.is_none() && !snapshot.is_some_and(|s| s.elevated) {
        let strip = Rect::from_min_size(inner.min, vec2(inner.width(), 28.0));
        banner(ui, strip, found, acts);
        inner.min.y += 34.0;
    }
    grid_area(ui, app, map, inner, (on, tier), acts)
}

/// The note across the top when there is no bitmap: used and free space needs admin.
fn banner(ui: &mut egui::Ui, rect: Rect, found: &VolRef<'_>, acts: &mut Vec<Act>) {
    ui.painter().rect_filled(rect, 6.0, theme::inset(ui));
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(8.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    if widgets::link_chip(&mut row, "Analyze as admin").clicked() {
        acts.push(Act::Analyze(found.disk.id.clone()));
    }
    let text = "Used and free space needs admin. Files you can read are still placed.";
    let label = RichText::new(text).size(12.5).color(theme::muted(&row));
    row.add(egui::Label::new(label).truncate());
}

fn grid_area(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    map: &ClusterMap,
    inner: Rect,
    (on, tier): (&Overlays, Tier),
    acts: &mut Vec<Act>,
) -> Option<Drawn> {
    let (cell, gap) = cells::cell_size(tier);
    let dims = cells::grid(inner, cell, gap);
    let count = dims.0 * dims.1;
    let width = dims.0 as f32 * (cell + gap) - gap;
    let origin = pos2(inner.left() + (inner.width() - width) / 2.0, inner.top());
    let key = cells::CellKey {
        area: [inner.width().round() as i32, inner.height().round() as i32],
        cell: (cell * 10.0) as i32,
        overlays: *on,
        taken_ms: map.taken_ms,
        files: map.files.len(),
        bins: map.bins.is_some(),
        dark: ui.visuals().dark_mode,
        cyber: theme::is_cyber(),
        volume: map.volume.0.clone(),
    };
    let ctx = ui.ctx().clone();
    let id = Id::new("disks-layout-cells");
    let cached = ctx
        .data(|data| data.get_temp::<cells::CellCache>(id))
        .filter(|cache| cache.key == key && cache.origin == origin);
    let cache = cached.unwrap_or_else(|| {
        let built = cells::build(ui, map, on, dims, origin, (cell, gap), key);
        ctx.data_mut(|data| data.insert_temp(id, built.clone()));
        built
    });
    cells::paint(ui, &cache, map.bins.is_none());
    let per = u128::from(map.total_clusters) * u128::from(map.cluster_bytes) / count.max(1) as u128;
    ctx.data_mut(|data| data.insert_temp(Id::new("disks-layout-cell-bytes"), per as u64));
    let hover = interact(ui, app, &cache, (origin, dims, cell, gap), acts);
    pulse(ui, app.disks.ui.pulse, map, &cache, count);
    Some(Drawn {
        cache,
        cells: count,
        hover,
    })
}

/// Hover, click and selection.
fn interact(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    cache: &cells::CellCache,
    (origin, dims, cell, gap): (egui::Pos2, (usize, usize), f32, f32),
    acts: &mut Vec<Act>,
) -> Option<usize> {
    let size = vec2(dims.0 as f32 * (cell + gap), dims.1 as f32 * (cell + gap));
    let response = ui.interact(
        Rect::from_min_size(origin, size),
        Id::new("disks-layout-grid"),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Other,
            true,
            "Physical layout map of the volume. Hover a cell to see its files.",
        )
    });
    let hover = response
        .hover_pos()
        .and_then(|pos| cells::cell_at(origin, dims, pos, cell, gap));
    if let Some(index) = hover {
        widgets::cells::hover_outline(ui, cache.cells[index].0);
    }
    let selected = app.disks.ui.cell.filter(|index| *index < cache.cells.len());
    if let Some(index) = selected {
        widgets::cells::select_outline(ui, cache.cells[index].0);
    }
    if response.clicked() {
        acts.push(Act::Cell(hover.filter(|index| Some(*index) != selected)));
    }
    hover
}

/// Outline every cell of the file whose row the pointer is on.
fn pulse(
    ui: &egui::Ui,
    app_pulse: Option<usize>,
    map: &ClusterMap,
    cache: &cells::CellCache,
    count: usize,
) {
    let id = Id::new("disks-layout-pulse");
    let hovered = ui
        .ctx()
        .data(|data| data.get_temp::<Option<usize>>(id))
        .flatten();
    let file = app_pulse.or(hovered).filter(|file| *file < map.files.len());
    let Some(file) = file else {
        return;
    };
    let wave = 0.5 + 0.5 * (ui.input(|input| input.time) * 5.0).sin() as f32;
    let stroke = egui::Stroke::new(1.5_f32, theme::accent().gamma_multiply(0.4 + 0.6 * wave));
    for index in detail::file_cells(map, file, count).into_iter().take(4000) {
        if let Some((rect, _)) = cache.cells.get(index) {
            ui.painter()
                .rect_stroke(*rect, 1.0, stroke, egui::StrokeKind::Outside);
        }
    }
    ui.ctx().request_repaint();
}
