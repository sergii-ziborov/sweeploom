//! Per-frame Sankey painting: cached ribbons, feathered edges, hover, bars and labels.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Galley, Painter, Rect, Shape, Stroke, StrokeKind,
    Ui, UiBuilder, pos2, vec2,
};

use super::ctx::NetCtx;
use super::sankey_layout::{LabelWidths, Layout, NODE_W, PAD};
use super::sankey_model::{Model, Node};
use super::sankey_paint::{Edges, Hit, Scene, band_alpha, color_of, push_strip};
use crate::format::format_bytes;
use crate::theme;

/// Smallest bar that keeps its label while not hovered.
const LABEL_MIN: f32 = 10.0;
const LABEL_SIZE: f32 = 12.5;

/// Weight text of a node: connections or bytes.
#[must_use]
pub(crate) fn value_text(node: &Node, bytes: bool) -> String {
    if bytes {
        format_bytes(node.bytes)
    } else {
        node.count.to_string()
    }
}

/// App label with its process count: `chrome.exe ×12`.
#[must_use]
pub(crate) fn app_label(node: &Node) -> String {
    if node.procs > 1 && !node.other {
        format!("{} \u{00d7}{}", node.label, node.procs)
    } else {
        node.label.clone()
    }
}

fn galley(painter: &Painter, text: &str, color: Color32, max_width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: FontId::proportional(LABEL_SIZE),
            color,
            ..TextFormat::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width(max_width.max(8.0));
    painter.layout_job(job)
}

/// Gutter widths the labels want.
#[must_use]
pub(crate) fn measure(ui: &Ui, model: &Model, bytes: bool) -> LabelWidths {
    let painter = ui.painter();
    let width = |text: &str| galley(painter, text, Color32::WHITE, 400.0).size().x;
    let mut widths = LabelWidths {
        left: 0.0,
        right: 0.0,
    };
    for node in &model.nodes {
        let value = value_text(node, bytes);
        match node.col {
            0 => {
                widths.left = widths
                    .left
                    .max(20.0 + width(&app_label(node)) + 12.0 + width(&value) + 8.0)
            }
            2 => {
                widths.right = widths
                    .right
                    .max(width(&format!("{} \u{00b7} {value}", node.label)) + 18.0)
            }
            _ => {}
        }
    }
    widths
}

/// Link indices lit by a hover.
#[must_use]
pub(crate) fn highlighted(scene: &Scene, hit: Hit) -> Vec<usize> {
    let links = &scene.model.links;
    match hit {
        Hit::Band(at) => vec![at],
        Hit::Node(node) => (0..links.len())
            .filter(|&at| {
                let link = &links[at];
                link.from == node
                    || link.to == node
                    || (scene.model.nodes[node].col == 0
                        && scene.model.nodes[link.from].col == 1
                        && link.app == node)
            })
            .collect(),
    }
}

/// Paint the scene.
pub(crate) fn paint(ui: &mut Ui, scene: &Scene, hover: Option<Hit>, ctx: &NetCtx) {
    let painter = ui.painter_at(scene.rect);
    titles(ui, &painter, scene);
    painter.add(Shape::Mesh(Arc::clone(&scene.mesh)));
    let edge_alpha = 0.6;
    for (edge, color) in scene.edges.iter().zip(&scene.colors) {
        let stroke = Stroke::new(1.0_f32, color.gamma_multiply(edge_alpha));
        painter.add(Shape::line(edge.top.clone(), stroke));
        painter.add(Shape::line(edge.bottom.clone(), stroke));
    }
    if let Some(hit) = hover {
        let dim = theme::card_fill(ui).gamma_multiply(0.55);
        painter.rect_filled(scene.layout.plot.expand(PAD / 2.0), 0.0, dim);
        for at in highlighted(scene, hit) {
            lit_band(ui, &painter, &scene.edges[at], scene.colors[at]);
        }
    }
    bars(ui, &painter, scene, hover);
    labels(ui, &painter, scene, hover, ctx);
}

fn lit_band(ui: &Ui, painter: &Painter, edges: &Edges, color: Color32) {
    let mut mesh = egui::Mesh::default();
    push_strip(
        &mut mesh,
        edges,
        color.gamma_multiply((band_alpha(ui) * 2.0).max(0.85)),
    );
    painter.add(Shape::mesh(mesh));
    let bright = theme::lerp(color, Color32::WHITE, 0.3);
    let stroke = Stroke::new(1.5_f32, bright);
    painter.add(Shape::line(edges.top.clone(), stroke));
    painter.add(Shape::line(edges.bottom.clone(), stroke));
}

fn titles(ui: &Ui, painter: &Painter, scene: &Scene) {
    let muted = theme::muted(ui);
    let plot = scene.layout.plot;
    let y = scene.rect.top() + PAD;
    let font = FontId::proportional(11.5);
    let (x1, x2) = (scene.layout.column_x(1), scene.layout.column_x(2));
    painter.text(
        pos2(plot.left(), y),
        Align2::LEFT_TOP,
        "App",
        font.clone(),
        muted,
    );
    painter.text(
        pos2(x1 + NODE_W / 2.0, y),
        Align2::CENTER_TOP,
        "Service",
        font.clone(),
        muted,
    );
    painter.text(
        pos2(x2 + NODE_W + 8.0, y),
        Align2::LEFT_TOP,
        "Destination",
        font,
        muted,
    );
}

fn bars(ui: &Ui, painter: &Painter, scene: &Scene, hover: Option<Hit>) {
    for (at, node) in scene.model.nodes.iter().enumerate() {
        let mut color = color_of(ui, node.color);
        if hover == Some(Hit::Node(at)) {
            color = theme::lerp(color, ui.visuals().strong_text_color(), 0.3);
        }
        painter.rect_filled(scene.layout.nodes[at], CornerRadius::same(2), color);
    }
}

/// Height of the clickable strip of an app or destination label.
const LABEL_H: f32 = 16.0;

/// Rect of the label painted for node `at`, or `Rect::NOTHING` when its bar is
/// too short to carry one. Hit testing and `labels` both read it, so a click
/// can only land where text is drawn.
///
/// - App: the icon, name and value span of the left gutter.
/// - Service: the pill.
/// - Destination: the text right of the bar.
#[must_use]
pub(crate) fn label_rect(
    painter: &Painter,
    model: &Model,
    layout: &Layout,
    at: usize,
    bytes: bool,
) -> Rect {
    if layout.nodes[at].height() < LABEL_MIN {
        return Rect::NOTHING;
    }
    label_geometry(painter, model, layout, at, bytes)
}

/// Where the label of node `at` goes, whatever the bar height.
fn label_geometry(
    painter: &Painter,
    model: &Model,
    layout: &Layout,
    at: usize,
    bytes: bool,
) -> Rect {
    let node = &model.nodes[at];
    let bar = layout.nodes[at];
    let mid = bar.center().y;
    let text = |room: f32| {
        let value = value_text(node, bytes);
        galley(
            painter,
            &format!("{} \u{00b7} {value}", node.label),
            Color32::WHITE,
            room,
        )
    };
    match node.col {
        0 => Rect::from_min_max(
            pos2(layout.plot.left(), mid - LABEL_H / 2.0),
            pos2(bar.left() - 4.0, mid + LABEL_H / 2.0),
        ),
        1 => Rect::from_center_size(bar.center(), text(160.0).size() + vec2(14.0, 4.0)),
        _ => Rect::from_min_size(
            pos2(bar.right() + 8.0, mid - LABEL_H / 2.0),
            vec2(text(layout.gutter_r - 18.0).size().x, LABEL_H),
        ),
    }
}

fn labels(ui: &mut Ui, painter: &Painter, scene: &Scene, hover: Option<Hit>, ctx: &NetCtx) {
    let ink = ui.visuals().text_color();
    let muted = theme::muted(ui);
    for (at, node) in scene.model.nodes.iter().enumerate() {
        let bar = scene.layout.nodes[at];
        let lit = hover == Some(Hit::Node(at));
        if bar.height() < LABEL_MIN && !lit {
            continue;
        }
        let rect = label_geometry(painter, &scene.model, &scene.layout, at, scene.bytes);
        let text = format!("{} \u{00b7} {}", node.label, value_text(node, scene.bytes));
        match node.col {
            0 => app_label_at(ui, painter, scene, at, (ink, muted), ctx),
            1 => {
                let g = galley(painter, &text, ink, 160.0);
                painter.rect(
                    rect,
                    CornerRadius::same(8),
                    theme::inset(ui),
                    theme::card_stroke(ui),
                    StrokeKind::Inside,
                );
                painter.galley(rect.center() - g.size() / 2.0, g, ink);
            }
            _ => {
                let g = galley(painter, &text, ink, scene.layout.gutter_r - 18.0);
                painter.galley(
                    pos2(rect.left(), rect.center().y - g.size().y / 2.0),
                    g,
                    ink,
                );
            }
        }
    }
}

/// Icon, name and value in the left gutter, right aligned against the bar.
fn app_label_at(
    ui: &mut Ui,
    painter: &Painter,
    scene: &Scene,
    at: usize,
    ink: (Color32, Color32),
    ctx: &NetCtx,
) {
    let node = &scene.model.nodes[at];
    let bar = scene.layout.nodes[at];
    let left = scene.layout.plot.left();
    let value = galley(painter, &value_text(node, scene.bytes), ink.1, 80.0);
    let value_pos = pos2(
        bar.left() - 8.0 - value.size().x,
        bar.center().y - value.size().y / 2.0,
    );
    let name_room = (value_pos.x - 8.0) - (left + 20.0);
    let name = galley(painter, &app_label(node), ink.0, name_room);
    painter.galley(
        pos2(left + 20.0, bar.center().y - name.size().y / 2.0),
        name,
        ink.0,
    );
    painter.galley(value_pos, value, ink.1);
    let icon = node.process.and_then(|key| ctx.icon(key));
    let rect = Rect::from_min_size(pos2(left, bar.center().y - 7.0), vec2(14.0, 14.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(("sankey-icon", at)));
    crate::brand::show_marked(&mut child, &node.label, None, icon.as_deref(), 14.0);
}
