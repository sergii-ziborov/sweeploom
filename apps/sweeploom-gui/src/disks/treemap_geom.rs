//! Squarified treemap geometry: rectangles of areas proportional to weights. Pure. Owner: D3.

use eframe::egui::{self, Rect, pos2, vec2};

/// Squarified rectangles for `weights` (largest first for the best shapes) inside `rect`, in the
/// order of the weights. A weight of zero or less gets an empty rectangle at the corner.
pub(in crate::disks) fn squarify(weights: &[f64], rect: Rect) -> Vec<Rect> {
    let none = Rect::from_min_size(rect.min, egui::Vec2::ZERO);
    let mut out = vec![none; weights.len()];
    let order: Vec<usize> = (0..weights.len()).filter(|&at| weights[at] > 0.0).collect();
    let total: f64 = order.iter().map(|&at| weights[at]).sum();
    let area = f64::from(rect.width()) * f64::from(rect.height());
    if order.is_empty() || area <= 0.0 {
        return out;
    }
    let areas: Vec<f64> = order.iter().map(|&at| weights[at] / total * area).collect();
    let mut rects = vec![none; areas.len()];
    let mut left = rect;
    let mut at = 0;
    while at < areas.len() {
        let short = f64::from(left.width().min(left.height()));
        let mut end = at + 1;
        let mut sum = areas[at];
        let mut worst = worst_ratio(&areas[at..end], sum, short);
        while end < areas.len() {
            let next = worst_ratio(&areas[at..=end], sum + areas[end], short);
            if next > worst {
                break;
            }
            sum += areas[end];
            worst = next;
            end += 1;
        }
        left = place_row(&areas[at..end], sum, left, &mut rects[at..end]);
        at = end;
    }
    for (slot, &index) in rects.into_iter().zip(&order) {
        out[index] = slot;
    }
    out
}
/// The worst aspect ratio of a row of `row` areas laid along a side of `short`.
fn worst_ratio(row: &[f64], sum: f64, short: f64) -> f64 {
    let (min, max) = row
        .iter()
        .fold((f64::MAX, 0.0_f64), |(lo, hi), a| (lo.min(*a), hi.max(*a)));
    let side = short * short;
    (side * max / (sum * sum)).max(sum * sum / (side * min))
}

/// Lay a row along the short side of `left`; the rest of `left` is returned.
fn place_row(row: &[f64], sum: f64, left: Rect, out: &mut [Rect]) -> Rect {
    let wide = left.width() >= left.height();
    if wide {
        let w = (sum / f64::from(left.height())) as f32;
        let mut y = left.top();
        for (slot, area) in out.iter_mut().zip(row) {
            let h = (*area / f64::from(w)) as f32;
            *slot = Rect::from_min_size(pos2(left.left(), y), vec2(w, h));
            y += h;
        }
        Rect::from_min_max(pos2(left.left() + w, left.top()), left.max)
    } else {
        let h = (sum / f64::from(left.width())) as f32;
        let mut x = left.left();
        for (slot, area) in out.iter_mut().zip(row) {
            let w = (*area / f64::from(h)) as f32;
            *slot = Rect::from_min_size(pos2(x, left.top()), vec2(w, h));
            x += w;
        }
        Rect::from_min_max(pos2(left.left(), left.top() + h), left.max)
    }
}
