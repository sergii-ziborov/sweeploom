//! Sankey scene: ribbons sampled into one cached triangle-strip mesh, plus the
//! edge lines and hit testing that go with it.
//!
//! There is no multisampling, so a mesh edge is jagged. Every band edge is also
//! stroked with a thin line in the band color; epaint feathers lines, which
//! hides the stair steps.

use std::sync::Arc;

use eframe::egui::{Color32, Mesh, Pos2, Rect, Ui};

use super::sankey_layout::{self as lay, Band, Layout};
use super::sankey_model::{ColorKey, Model};
use crate::theme;

/// Samples per edge.
pub(crate) const STEPS: usize = 24;

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// A node bar.
    Node(usize),
    /// A band, by link index.
    Band(usize),
}

/// Top and bottom edge of a band, sampled.
#[derive(Clone, Debug)]
pub(crate) struct Edges {
    /// Upper edge, left to right.
    pub top: Vec<Pos2>,
    /// Lower edge, left to right.
    pub bottom: Vec<Pos2>,
}

/// Everything the painter needs for one layout.
#[derive(Clone)]
pub(crate) struct Scene {
    /// Nodes and links.
    pub model: Model,
    /// Geometry.
    pub layout: Layout,
    /// Label rect of each node, `Rect::NOTHING` when the label is hidden.
    pub labels: Vec<Rect>,
    /// Sampled edges per link.
    pub edges: Vec<Edges>,
    /// Band colors per link, before alpha.
    pub colors: Vec<Color32>,
    /// All bands in one mesh.
    pub mesh: Arc<Mesh>,
    /// Weight is bytes, not connections.
    pub bytes: bool,
    /// The rect the scene was laid out in.
    pub rect: Rect,
}

/// Theme color of a slot.
#[must_use]
pub(crate) fn color_of(ui: &Ui, key: ColorKey) -> Color32 {
    match key {
        ColorKey::Index(slot) => theme::band(ui, slot),
        ColorKey::Rest => theme::series_rest(ui),
        ColorKey::Neutral => theme::border_strong(ui),
    }
}

/// Fill strength of a resting band: 0.35 light, 0.45 dark.
#[must_use]
pub(crate) fn band_alpha(ui: &Ui) -> f32 {
    if ui.visuals().dark_mode { 0.45 } else { 0.35 }
}

/// Sample both edges of a band.
#[must_use]
pub(crate) fn sample(band: &Band) -> Edges {
    let top = lay::curve(band.x0, band.src.0, band.x1, band.dst.0);
    let bottom = lay::curve(band.x0, band.src.1, band.x1, band.dst.1);
    let at = |points: &[Pos2; 4]| -> Vec<Pos2> {
        (0..=STEPS)
            .map(|step| lay::cubic_at(points, step as f32 / STEPS as f32))
            .collect()
    };
    Edges {
        top: at(&top),
        bottom: at(&bottom),
    }
}

/// A triangle strip between the two edges.
pub(crate) fn push_strip(mesh: &mut Mesh, edges: &Edges, color: Color32) {
    let base = mesh.vertices.len() as u32;
    for (top, bottom) in edges.top.iter().zip(&edges.bottom) {
        mesh.colored_vertex(*top, color);
        mesh.colored_vertex(*bottom, color);
    }
    for step in 0..edges.top.len().saturating_sub(1) as u32 {
        let at = base + step * 2;
        mesh.add_triangle(at, at + 1, at + 2);
        mesh.add_triangle(at + 1, at + 3, at + 2);
    }
}

/// Lay out and sample the model in `rect`.
#[must_use]
pub(crate) fn build(ui: &Ui, model: Model, rect: Rect, bytes: bool) -> Scene {
    let widths = super::sankey_draw::measure(ui, &model, bytes);
    let layout = lay::layout(&model, rect, widths);
    let labels = (0..model.nodes.len())
        .map(|at| super::sankey_draw::label_rect(ui.painter(), &model, &layout, at, bytes))
        .collect();
    let edges: Vec<Edges> = layout.bands.iter().map(sample).collect();
    let alpha = band_alpha(ui);
    let colors: Vec<Color32> = model
        .links
        .iter()
        .map(|link| color_of(ui, link.color))
        .collect();
    let mut mesh = Mesh::default();
    for (edge, color) in edges.iter().zip(&colors) {
        push_strip(&mut mesh, edge, color.gamma_multiply(alpha));
    }
    Scene {
        model,
        layout,
        labels,
        edges,
        colors,
        mesh: Arc::new(mesh),
        bytes,
        rect,
    }
}

/// What lies under `pos`: bars, then their visible labels, then bands.
#[must_use]
pub(crate) fn hit_test(scene: &Scene, pos: Pos2) -> Option<Hit> {
    if let Some(at) = scene
        .layout
        .nodes
        .iter()
        .position(|node| node.expand(2.0).contains(pos))
    {
        return Some(Hit::Node(at));
    }
    if let Some(at) = scene.labels.iter().position(|label| label.contains(pos)) {
        return Some(Hit::Node(at));
    }
    scene
        .edges
        .iter()
        .position(|edge| inside(edge, pos))
        .map(Hit::Band)
}

fn inside(edge: &Edges, pos: Pos2) -> bool {
    let (Some(first), Some(last)) = (edge.top.first(), edge.top.last()) else {
        return false;
    };
    if pos.x < first.x || pos.x > last.x {
        return false;
    }
    let at = edge
        .top
        .partition_point(|point| point.x <= pos.x)
        .clamp(1, edge.top.len() - 1)
        - 1;
    let lerp = |points: &[Pos2]| {
        let (a, b) = (points[at], points[at + 1]);
        let t = if (b.x - a.x).abs() < f32::EPSILON {
            0.0
        } else {
            (pos.x - a.x) / (b.x - a.x)
        };
        a.y + (b.y - a.y) * t
    };
    let (top, bottom) = (lerp(&edge.top), lerp(&edge.bottom));
    pos.y >= top.min(bottom) - 0.5 && pos.y <= top.max(bottom) + 0.5
}
