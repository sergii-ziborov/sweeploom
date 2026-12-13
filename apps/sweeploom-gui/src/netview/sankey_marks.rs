//! Watch markers on the map: a small dot where a node has alerts. Painted after
//! the cached mesh, so the scene cache key does not change.

use eframe::egui::{Pos2, Rect, Stroke, Ui, pos2};

use super::ctx::NetCtx;
use super::sankey_paint::Scene;
use super::watch_at::WatchAt;
use crate::theme;
use crate::watch::Mark;

/// Dot radius.
pub(crate) const RADIUS: f32 = 4.0;

/// The strongest marker among `names`, with their alerts added up.
fn union(names: &[String], mark: impl Fn(&str) -> Option<Mark>) -> Option<Mark> {
    let mut best: Option<Mark> = None;
    for found in names.iter().filter_map(|name| mark(name)) {
        best = Some(match best {
            Some(old) => Mark {
                severity: old.severity.max(found.severity),
                count: old.count + found.count,
            },
            None => found,
        });
    }
    best
}

/// Marker of node `at`. An `Other` node takes the strongest of its members.
#[must_use]
pub(crate) fn mark_of(watch: &WatchAt, scene: &Scene, at: usize) -> Option<Mark> {
    let node = &scene.model.nodes[at];
    let one = |name: &str| match node.col {
        0 => watch.mark_app(name),
        1 => watch.mark_service(name),
        _ => watch.mark_dest(name),
    };
    if node.other {
        union(&node.members, one)
    } else {
        one(&node.label)
    }
}

/// Markers of every node, in node order. Empty without Watch.
#[must_use]
pub(crate) fn marks(ctx: &NetCtx<'_>, scene: &Scene) -> Vec<Option<Mark>> {
    match ctx.alerts() {
        Some(watch) => (0..scene.model.nodes.len())
            .map(|at| mark_of(&watch, scene, at))
            .collect(),
        None => Vec::new(),
    }
}

/// Where the dot of node `at` sits: on the outer edge of its own bar, just below
/// the top, so it cannot be read as the corner of the node above (nodes are
/// only a few pixels apart). Apps and services take the right edge,
/// destinations the left; a service dot rides on the corner of its pill.
fn anchor(scene: &Scene, at: usize) -> Pos2 {
    let bar = scene.layout.nodes[at];
    let down = (RADIUS + 1.0).min(bar.height() / 2.0);
    match scene.model.nodes[at].col {
        0 => pos2(bar.right(), bar.top() + down),
        1 => {
            let pill: Rect = scene.labels[at];
            if pill.is_positive() {
                pos2(pill.right() - 2.0, pill.top() + 1.0)
            } else {
                pos2(bar.right(), bar.top() + down)
            }
        }
        _ => pos2(bar.left(), bar.top() + down),
    }
}

/// Paint one dot per marked node: tone of the severity, a ring in the card color.
pub(crate) fn paint(ui: &Ui, scene: &Scene, marks: &[Option<Mark>]) {
    let painter = ui.painter_at(scene.rect);
    let ring = Stroke::new(1.5_f32, theme::card_fill(ui));
    for (at, mark) in marks.iter().enumerate() {
        if let Some(mark) = mark {
            let fill = theme::tone(ui, mark.severity.tone());
            painter.circle(anchor(scene, at), RADIUS, fill, ring);
        }
    }
}
