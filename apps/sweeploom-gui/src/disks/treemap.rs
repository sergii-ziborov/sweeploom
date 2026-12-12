//! The Space map's treemap: squarified tiles two levels below the zoom folder. Owner: D3.
//!
//! Depth-1 tiles carry a 16 pt header with the name and size; depth-2 tiles fill the body. A
//! folder's loose files become a "(files)" tile of the folder's own class, and anything beyond
//! 40 tiles (12 at depth 2) merges into "N more". Layout is pure and cached by the caller.

use std::path::PathBuf;

use eframe::egui::{self, Align2, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sweeploom_disks::{SpaceClass, Verdict, VerdictSource};

use super::tree::SNode;

#[path = "treemap_geom.rs"]
pub(in crate::disks) mod geom;
use crate::disks::colors;
use crate::theme;

/// Tiles of the first level.
const TOP_TILES: usize = 40;
/// Tiles inside a first-level tile.
const INNER_TILES: usize = 12;
/// Height of a first-level tile's header strip.
const HEADER: f32 = 16.0;

/// What a tile stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::disks) enum TileKind {
    /// A folder.
    Dir,
    /// A large file.
    File,
    /// The loose files of the folder above.
    Files,
    /// This many smaller items, merged.
    More(usize),
}

/// One rectangle of the treemap.
#[derive(Clone, Debug)]
pub(in crate::disks) struct Tile {
    pub rect: Rect,
    /// 1 for the folder's children, 2 for theirs.
    pub depth: u8,
    pub kind: TileKind,
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub verdict: Verdict,
    /// A click zooms into it.
    pub zoomable: bool,
}

/// An entry before it has a rectangle.
struct Item<'a> {
    node: Option<&'a SNode>,
    kind: TileKind,
    name: String,
    bytes: u64,
    verdict: Verdict,
}

/// The entries of `node`'s tiles: its largest `cap` children, the rest merged, its loose files.
fn items_of(node: &SNode, cap: usize) -> Vec<Item<'_>> {
    let mut items: Vec<Item<'_>> = node
        .kids
        .iter()
        .filter(|kid| kid.bytes > 0)
        .take(cap)
        .map(|kid| Item {
            node: Some(kid),
            kind: if kid.is_file {
                TileKind::File
            } else {
                TileKind::Dir
            },
            name: kid.name.clone(),
            bytes: kid.bytes,
            verdict: kid.verdict.clone(),
        })
        .collect();
    let rest: Vec<&SNode> = node
        .kids
        .iter()
        .filter(|kid| kid.bytes > 0)
        .skip(cap)
        .collect();
    if !rest.is_empty() {
        let bytes = rest.iter().map(|kid| kid.bytes).sum();
        items.push(Item {
            node: None,
            kind: TileKind::More(rest.len()),
            name: format!("{} more", rest.len()),
            bytes,
            verdict: Verdict {
                class: SpaceClass::Free,
                reason: "Smaller items, merged into one tile.".to_owned(),
                source: VerdictSource::Default,
            },
        });
    }
    let loose = node.leftover();
    if loose > 0 {
        items.push(Item {
            node: None,
            kind: TileKind::Files,
            name: "(files)".to_owned(),
            bytes: loose,
            verdict: node.verdict.clone(),
        });
    }
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    items
}

fn tile_of(item: &Item<'_>, parent: &SNode, rect: Rect, depth: u8) -> Tile {
    let path = item
        .node
        .map_or_else(|| parent.path.clone(), |n| n.path.clone());
    Tile {
        rect,
        depth,
        kind: item.kind,
        name: item.name.clone(),
        path,
        bytes: item.bytes,
        verdict: item.verdict.clone(),
        zoomable: depth == 1
            && item.kind == TileKind::Dir
            && item.node.is_some_and(|n| !n.kids.is_empty()),
    }
}

/// Tiles for the children of `node` inside `rect`.
pub(in crate::disks) fn layout(node: &SNode, rect: Rect) -> Vec<Tile> {
    let mut out = Vec::new();
    let items = items_of(node, TOP_TILES);
    let weights: Vec<f64> = items.iter().map(|item| item.bytes as f64).collect();
    for (item, area) in items.iter().zip(geom::squarify(&weights, rect)) {
        out.push(tile_of(item, node, area, 1));
        let Some(inner) = item.node.filter(|n| !n.is_file && !n.kids.is_empty()) else {
            continue;
        };
        if area.width() < 60.0 || area.height() < 44.0 {
            continue;
        }
        let body = Rect::from_min_max(
            area.min + vec2(2.0, HEADER + 2.0),
            area.max - vec2(2.0, 2.0),
        );
        let sub = items_of(inner, INNER_TILES);
        let weights: Vec<f64> = sub.iter().map(|item| item.bytes as f64).collect();
        for (child, rect) in sub.iter().zip(geom::squarify(&weights, body)) {
            out.push(tile_of(child, inner, rect, 2));
        }
    }
    out
}

/// The deepest tile under `pos`.
pub(in crate::disks) fn tile_at(tiles: &[Tile], pos: Pos2) -> Option<usize> {
    (0..tiles.len())
        .rev()
        .find(|&at| tiles[at].rect.contains(pos) && tiles[at].rect.area() > 0.0)
}

/// What happened on the treemap this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::disks) struct Hit {
    pub clicked: Option<usize>,
    pub secondary: Option<usize>,
}

/// Paint `tiles` and report clicks. Hover shows a tooltip with the verdict and its reason.
pub(in crate::disks) fn paint(
    ui: &mut egui::Ui,
    id: Id,
    rect: Rect,
    tiles: &[Tile],
) -> (Hit, egui::Response) {
    let response = ui.interact(rect, id, Sense::click());
    let hot = response.hover_pos().and_then(|pos| tile_at(tiles, pos));
    for (at, tile) in tiles.iter().enumerate() {
        paint_tile(ui, tile, hot == Some(at));
    }
    if let Some(tile) = hot.map(|at| &tiles[at]) {
        if tile.zoomable {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.clone().on_hover_ui_at_pointer(|ui| tip(ui, tile));
    }
    let hit = Hit {
        clicked: response.clicked().then_some(hot).flatten(),
        secondary: response.secondary_clicked().then_some(hot).flatten(),
    };
    (hit, response)
}

fn paint_tile(ui: &egui::Ui, tile: &Tile, hot: bool) {
    let class = &tile.verdict.class;
    let fill = colors::tile_fill(ui, class, tile.depth, hot);
    let r = tile.rect.shrink(0.5);
    if r.width() < 1.0 || r.height() < 1.0 {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(r, 2.0, fill);
    if *class == SpaceClass::Unmeasured {
        crate::widgets::cells::paint_hatch(ui, r);
    }
    if tile.depth == 1 {
        let top = colors::class_fill(ui, class);
        painter.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0_f32, top));
    }
    if hot {
        painter.rect_stroke(
            r,
            2.0,
            Stroke::new(1.0_f32, ui.visuals().text_color().gamma_multiply(0.5)),
            StrokeKind::Inside,
        );
    }
    label(ui, tile, r, fill);
}

/// Name and size: a header strip at depth 1, the name inside a depth-2 tile.
fn label(ui: &egui::Ui, tile: &Tile, r: Rect, fill: egui::Color32) {
    if r.width() < 60.0 || (r.height() < 28.0 && tile.depth == 2) || r.height() < HEADER {
        return;
    }
    let ink = colors::ink_on(fill);
    let painter = ui.painter().with_clip_rect(r.shrink(2.0));
    let size = crate::format::format_bytes(tile.bytes);
    let font = FontId::proportional(11.5);
    if tile.depth == 1 {
        let y = r.top() + HEADER / 2.0 + 1.0;
        painter.text(
            pos2(r.left() + 5.0, y),
            Align2::LEFT_CENTER,
            &tile.name,
            font.clone(),
            ink,
        );
        let wide = r.width() >= 120.0;
        if wide {
            painter.text(
                pos2(r.right() - 5.0, y),
                Align2::RIGHT_CENTER,
                size,
                font,
                ink,
            );
        }
    } else {
        let at = pos2(r.left() + 4.0, r.top() + 4.0);
        painter.text(at, Align2::LEFT_TOP, &tile.name, font.clone(), ink);
        painter.text(
            at + vec2(0.0, 13.0),
            Align2::LEFT_TOP,
            size,
            font,
            ink.gamma_multiply(0.8),
        );
    }
}

/// Words for what decided a verdict.
pub(in crate::disks) const fn source_label(source: VerdictSource) -> &'static str {
    match source {
        VerdictSource::HardRule => "System data, never offered",
        VerdictSource::Cleanup => "Cleanup",
        VerdictSource::Rule => "Rule",
        VerdictSource::Category => "Folder type",
        VerdictSource::Parent => "Same as the folder above",
        VerdictSource::Default => "Not recognized",
    }
}

fn tip(ui: &mut egui::Ui, tile: &Tile) {
    ui.set_max_width(360.0);
    ui.label(egui::RichText::new(crate::format::short_path(&tile.path)).strong());
    let size = crate::format::format_bytes(tile.bytes);
    ui.horizontal(|ui| {
        ui.label(size);
        colors::class_pill(ui, &tile.verdict.class);
    });
    ui.label(&tile.verdict.reason);
    let muted = theme::muted(ui);
    ui.label(
        egui::RichText::new(source_label(tile.verdict.source))
            .size(12.0)
            .color(muted),
    );
}
