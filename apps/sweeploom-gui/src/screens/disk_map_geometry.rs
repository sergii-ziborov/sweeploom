//! Angular geometry for the sunburst layout.
use std::f32::consts::TAU;

/// End angle of the folders, and whether Free / Not read arcs follow them.
pub(super) fn volume_end(scanned: u64, volume: Option<(u64, u64)>, start: f32) -> (f32, bool) {
    match volume {
        Some((total, available))
            if total > 0 && available <= total && scanned.saturating_add(available) <= total =>
        {
            let end = f64::from(start) + f64::from(TAU) * scanned as f64 / total as f64;
            (end as f32, true)
        }
        _ => (start + TAU, false),
    }
}

/// `weights.len() + 1` boundaries from `start` to `end`; the last is `end` exactly.
pub(super) fn bounds(start: f32, end: f32, weights: &[u64]) -> Vec<f32> {
    let total: u64 = weights.iter().sum();
    let mut out = Vec::with_capacity(weights.len() + 1);
    out.push(start);
    let mut sum = 0_u64;
    for (index, weight) in weights.iter().enumerate() {
        sum = sum.saturating_add(*weight);
        if index + 1 == weights.len() || total == 0 {
            out.push(end);
        } else {
            let at = f64::from(start) + f64::from(end - start) * sum as f64 / total as f64;
            out.push((at as f32).clamp(start, end));
        }
    }
    out
}
