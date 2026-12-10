//! Sankey geometry: column order, node boxes and where every band attaches.
//! Pure functions over the model; nothing here touches egui state.

use eframe::egui::{Pos2, Rect, pos2, vec2};

use super::sankey_model::Model;

/// Width of a node bar.
pub(crate) const NODE_W: f32 = 10.0;
/// Space between nodes of a column.
pub(crate) const GAP: f32 = 6.0;
/// Padding around the plot.
pub(crate) const PAD: f32 = 12.0;
/// Height of the row with the column titles.
pub(crate) const HEADER: f32 = 20.0;
/// A node is never thinner than this.
const MIN_NODE: f32 = 3.0;

/// How wide the label gutters want to be, measured by the painter.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LabelWidths {
    /// Widest app label: icon, name and value.
    pub left: f32,
    /// Widest destination label: name and value.
    pub right: f32,
}

/// Where one band leaves its source and enters its target.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Band {
    /// Right edge of the source bar.
    pub x0: f32,
    /// Left edge of the target bar.
    pub x1: f32,
    /// Top and bottom at the source.
    pub src: (f32, f32),
    /// Top and bottom at the target.
    pub dst: (f32, f32),
}

/// The finished layout.
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    /// Area for bars and ribbons.
    pub plot: Rect,
    /// Right gutter width.
    pub gutter_r: f32,
    /// Bar of each node.
    pub nodes: Vec<Rect>,
    /// Attachment of each link, in link order.
    pub bands: Vec<Band>,
    /// Node indices per column, top to bottom.
    pub order: [Vec<usize>; 3],
}

impl Layout {
    /// Left edge of the bars of `col`, or the plot's left edge when it is empty.
    #[must_use]
    pub(crate) fn column_x(&self, col: usize) -> f32 {
        self.order[col]
            .first()
            .map_or(self.plot.left(), |&at| self.nodes[at].left())
    }
}

/// The plot inside `rect`: 12 px padding and a header row for the titles.
#[must_use]
pub(crate) fn plot_rect(rect: Rect) -> Rect {
    Rect::from_min_max(
        pos2(rect.left() + PAD, rect.top() + PAD + HEADER),
        pos2(rect.right() - PAD, rect.bottom() - PAD),
    )
}

/// Gutter widths: apps 120 to 180, destinations 140 to 200.
#[must_use]
pub(crate) fn gutters(widths: LabelWidths) -> (f32, f32) {
    (
        widths.left.clamp(120.0, 180.0),
        widths.right.clamp(140.0, 200.0),
    )
}

/// Cubic through `(x0, y0)` and `(x1, y1)` with horizontal tangents at both ends.
#[must_use]
pub(crate) fn curve(x0: f32, y0: f32, x1: f32, y1: f32) -> [Pos2; 4] {
    let mid = (x0 + x1) / 2.0;
    [pos2(x0, y0), pos2(mid, y0), pos2(mid, y1), pos2(x1, y1)]
}

/// Point of a cubic at `t`.
#[must_use]
pub(crate) fn cubic_at(p: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    pos2(
        a * p[0].x + b * p[1].x + c * p[2].x + d * p[3].x,
        a * p[0].y + b * p[1].y + c * p[2].y + d * p[3].y,
    )
}

/// Node order per column: apps by weight, then one barycenter pass for the
/// service and destination columns. `Other` is always last.
#[must_use]
pub(crate) fn order_columns(model: &Model) -> [Vec<usize>; 3] {
    let mut cols: [Vec<usize>; 3] = Default::default();
    for (at, node) in model.nodes.iter().enumerate() {
        cols[node.col].push(at);
    }
    let by_weight = |model: &Model, a: usize, b: usize| {
        let (x, y) = (&model.nodes[a], &model.nodes[b]);
        x.other
            .cmp(&y.other)
            .then_with(|| y.value.total_cmp(&x.value))
            .then_with(|| x.label.cmp(&y.label))
    };
    cols[0].sort_by(|&a, &b| by_weight(model, a, b));
    for col in 1..3 {
        let mut place = vec![0.0_f64; model.nodes.len()];
        for (rank, &at) in cols[col - 1].iter().enumerate() {
            place[at] = rank as f64;
        }
        let mut bary = vec![0.0_f64; model.nodes.len()];
        let mut weight = vec![0.0_f64; model.nodes.len()];
        for link in model
            .links
            .iter()
            .filter(|link| model.nodes[link.to].col == col)
        {
            bary[link.to] += place[link.from] * link.value;
            weight[link.to] += link.value;
        }
        let mean = |at: usize| {
            if weight[at] > 0.0 {
                bary[at] / weight[at]
            } else {
                0.0
            }
        };
        cols[col].sort_by(|&a, &b| {
            model.nodes[a]
                .other
                .cmp(&model.nodes[b].other)
                .then_with(|| mean(a).total_cmp(&mean(b)))
                .then_with(|| by_weight(model, a, b))
        });
    }
    cols
}

/// Lay the model out inside `rect`.
#[must_use]
pub(crate) fn layout(model: &Model, rect: Rect, widths: LabelWidths) -> Layout {
    let plot = plot_rect(rect);
    let (gutter_l, gutter_r) = gutters(widths);
    let order = order_columns(model);
    let x0 = plot.left() + gutter_l;
    let x2 = (plot.right() - gutter_r - NODE_W).max(x0 + 4.0 * NODE_W);
    let xs = [x0, (x0 + x2) / 2.0, x2];
    let nodes = node_boxes(model, &order, plot, xs);
    let bands = bands(model, &order, &nodes);
    Layout {
        plot,
        gutter_r,
        nodes,
        bands,
        order,
    }
}

/// Points per unit of weight: the tightest column decides.
fn scale(model: &Model, order: &[Vec<usize>; 3], height: f32) -> f32 {
    if model.total <= 0.0 {
        return 0.0;
    }
    let tightest = order
        .iter()
        .filter(|col| !col.is_empty())
        .map(|col| (height - GAP * (col.len() - 1) as f32).max(0.0) / model.total as f32)
        .fold(f32::INFINITY, f32::min);
    if tightest.is_finite() {
        tightest.max(0.0)
    } else {
        0.0
    }
}

fn node_boxes(model: &Model, order: &[Vec<usize>; 3], plot: Rect, xs: [f32; 3]) -> Vec<Rect> {
    let s = scale(model, order, plot.height());
    let mut boxes = vec![Rect::NOTHING; model.nodes.len()];
    for (col, members) in order.iter().enumerate() {
        let heights: Vec<f32> = members
            .iter()
            .map(|&at| (model.nodes[at].value as f32 * s).max(MIN_NODE))
            .collect();
        let used = heights.iter().sum::<f32>() + GAP * members.len().saturating_sub(1) as f32;
        let mut y = plot.top() + ((plot.height() - used).max(0.0)) / 2.0;
        for (&at, height) in members.iter().zip(heights) {
            boxes[at] = Rect::from_min_size(pos2(xs[col], y), vec2(NODE_W, height));
            y += height + GAP;
        }
    }
    boxes
}

/// Stack the bands of every node by the position of the node on the far end.
fn bands(model: &Model, order: &[Vec<usize>; 3], nodes: &[Rect]) -> Vec<Band> {
    let mut out: Vec<Band> = model
        .links
        .iter()
        .map(|link| Band {
            x0: nodes[link.from].right(),
            x1: nodes[link.to].left(),
            src: (0.0, 0.0),
            dst: (0.0, 0.0),
        })
        .collect();
    for at in order.iter().flatten().copied() {
        let r = nodes[at];
        let mut leaving: Vec<usize> = (0..model.links.len())
            .filter(|&l| model.links[l].from == at)
            .collect();
        leaving.sort_by(|&a, &b| {
            let (ya, yb) = (
                nodes[model.links[a].to].top(),
                nodes[model.links[b].to].top(),
            );
            ya.total_cmp(&yb).then(a.cmp(&b))
        });
        stack(model, &leaving, r, |l, top, bottom| {
            out[l].src = (top, bottom)
        });
        let mut entering: Vec<usize> = (0..model.links.len())
            .filter(|&l| model.links[l].to == at)
            .collect();
        entering.sort_by(|&a, &b| {
            let (ya, yb) = (
                nodes[model.links[a].from].top(),
                nodes[model.links[b].from].top(),
            );
            ya.total_cmp(&yb).then(a.cmp(&b))
        });
        stack(model, &entering, r, |l, top, bottom| {
            out[l].dst = (top, bottom)
        });
    }
    out
}

/// Split the height of `node` among `links` in proportion to their weight, so
/// the thicknesses always add up to the node height.
fn stack(model: &Model, links: &[usize], node: Rect, mut set: impl FnMut(usize, f32, f32)) {
    let total: f64 = links.iter().map(|&l| model.links[l].value).sum();
    let mut y = node.top();
    for &l in links {
        let share = if total > 0.0 {
            model.links[l].value / total
        } else {
            1.0 / links.len() as f64
        };
        let height = node.height() * share as f32;
        set(l, y, y + height);
        y += height;
    }
}
