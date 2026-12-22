//! Space map: the treemap card, the Easy list and the empty state. Owner: D3.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, CornerRadius, Id, Rect, RichText, StrokeKind, UiBuilder, pos2};
use sweeploom_disks::VerdictSource;

use super::TreeCache;
use super::list::{MenuTarget, deletable, list_card, menu};
use super::tree;
use super::treemap::{self, Tile};
use crate::app::SweepLoomApp;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::{VolRef, short_name};
use crate::theme::{self, Tone};
use crate::widgets::{
    self,
    fit::{self, Tier},
};

/// The page is wide enough for the treemap and the Easy list side by side.
pub(super) const WIDE: f32 = 900.0;
/// Width of the Easy list column.
const LIST_W: f32 = 300.0;

fn pane_id() -> Id {
    Id::new("disks-space-pane")
}

/// The narrow page shows the Easy list instead of the map.
pub(super) fn list_pane(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(pane_id()))
        .unwrap_or(false)
}

/// Switch the narrow page between the map and the list.
pub(super) fn set_pane(ctx: &egui::Context, list: bool) {
    ctx.data_mut(|data| data.insert_temp(pane_id(), list));
}

/// Tiles laid out for one zoom folder and size.
#[derive(Clone)]
struct TileCache {
    key: (u64, Option<PathBuf>, i32, i32),
    tiles: Arc<Vec<Tile>>,
}

pub(super) fn card_bg(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::card_fill(ui),
        theme::card_stroke(ui),
        StrokeKind::Inside,
    );
}

/// The map and the list, by width: side by side from 900 pt, else one of them.
pub(super) fn show(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    cache: &TreeCache,
    _tier: Tier,
    acts: &mut Vec<Act>,
) {
    fit::trailing(ui, 0.0, |ui, _| {
        let full = ui.available_rect_before_wrap();
        if full.width() >= WIDE {
            let split = full.right() - LIST_W;
            let map = Rect::from_min_max(full.min, pos2(split - theme::MD, full.bottom()));
            let side = Rect::from_min_max(pos2(split, full.top()), full.max);
            map_card(ui, app, cache, map, acts);
            list_card(ui, app, cache, side, acts);
        } else if list_pane(ui.ctx()) {
            list_card(ui, app, cache, full, acts);
        } else {
            map_card(ui, app, cache, full, acts);
        }
    });
}

fn tiles_for(
    ctx: &egui::Context,
    cache: &TreeCache,
    zoom: Option<&std::path::Path>,
    area: Rect,
) -> Arc<Vec<Tile>> {
    let key = (
        cache.stamp,
        zoom.map(std::path::Path::to_path_buf),
        area.width().round() as i32,
        area.height().round() as i32,
    );
    let id = Id::new("disks-space-tiles");
    if let Some(hit) = ctx
        .data(|data| data.get_temp::<TileCache>(id))
        .filter(|hit| hit.key == key)
    {
        return hit.tiles;
    }
    let chain = zoom.map(|zoom| tree::chain(&cache.tree.root, zoom));
    let node = chain
        .as_ref()
        .and_then(|chain| chain.last().copied())
        .unwrap_or(&cache.tree.root);
    let tiles = Arc::new(treemap::layout(node, area));
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            TileCache {
                key,
                tiles: Arc::clone(&tiles),
            },
        );
    });
    tiles
}

fn map_card(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    cache: &TreeCache,
    rect: Rect,
    acts: &mut Vec<Act>,
) {
    card_bg(ui, rect);
    let area = rect.shrink(8.0);
    let tiles = tiles_for(ui.ctx(), cache, app.disks.ui.zoom.as_deref(), area);
    if tiles.is_empty() {
        let at = area.center();
        let text = RichText::new("Nothing to show in this folder.").color(theme::muted(ui));
        ui.painter().text(
            at,
            egui::Align2::CENTER_CENTER,
            text.text(),
            egui::FontId::proportional(13.0),
            theme::muted(ui),
        );
        return;
    }
    let (hit, response) = treemap::paint(ui, Id::new("disks-treemap"), area, &tiles);
    if let Some(tile) = hit
        .clicked
        .map(|at| &tiles[at])
        .filter(|tile| tile.zoomable)
    {
        acts.push(Act::Zoom(Some(tile.path.clone())));
    }
    if let Some(tile) = hit.secondary.map(|at| &tiles[at]) {
        let target = MenuTarget {
            path: tile.path.clone(),
            cleanup: tile.verdict.source == VerdictSource::Cleanup,
            deletable: deletable(tile.kind),
        };
        ui.ctx()
            .data_mut(|data| data.insert_temp(Id::new("disks-space-menu"), target));
    }
    response.context_menu(|ui| menu(ui, acts));
}

/// Nothing scanned for this volume yet: say so and offer the scan.
pub(super) fn empty(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    found: &VolRef<'_>,
    acts: &mut Vec<Act>,
) {
    let name = short_name(found.volume);
    fit::trailing(ui, 0.0, |ui, _| {
        let rect = ui.available_rect_before_wrap();
        card_bg(ui, rect);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink(16.0))
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        child.set_clip_rect(rect.intersect(child.clip_rect()));
        child.add_space(((rect.height() - 140.0) / 2.0).max(0.0));
        empty_text(&mut child, app, &name);
        let root = crate::disks::view_state::root_of(found.volume);
        if let Some(root) = root
            && !app.scanning
            && widgets::primary_button(&mut child, &format!("Scan {name}")).clicked()
        {
            acts.push(Act::Scan(root));
        }
        child.add_space(theme::XS);
        widgets::caption(
            &mut child,
            "Uses the same scan as Cleanup \u{203a} Explorer.",
        );
    });
}

fn empty_text(ui: &mut egui::Ui, app: &SweepLoomApp, name: &str) {
    if app.scanning {
        ui.spinner();
        let line = format!(
            "Scanning\u{2026} {} files \u{b7} {}",
            app.scan_entries,
            crate::format::format_bytes(app.scan_bytes)
        );
        ui.label(RichText::new(line).strong());
        return;
    }
    ui.label(
        RichText::new(format!("See where the space on {name} goes"))
            .strong()
            .size(16.0),
    );
    let line = match app.inventory.as_ref() {
        Some(report) => format!(
            "The current scan is of {}. Scan {name} to color it Easy, Review and Keep.",
            crate::format::short_path(&report.root)
        ),
        None => format!("Scan {name} to color its folders Easy, Review and Keep."),
    };
    widgets::caption(ui, line);
    if let Some(error) = &app.inventory_error {
        ui.label(RichText::new(error).color(theme::tone(ui, Tone::Warn)));
    }
}
