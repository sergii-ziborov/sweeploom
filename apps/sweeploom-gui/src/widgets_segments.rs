//! Geometry of the stacked bar: one rect per value, shared by the drawing and
//! the click test so they always agree.

use eframe::egui::{Rect, pos2};

/// One rect per value inside `rect`, `None` for a zero or negative value.
///
/// Every drawn segment is at least `min_w` wide, so a sliver stays visible;
/// the widths still add up to the bar, so the last segment ends exactly at
/// `rect.right()`. When the minimums alone do not fit the bar, the segments
/// share it equally.
pub fn segment_rects(rect: Rect, values: &[f64], gap: f32, min_w: f32) -> Vec<Option<Rect>> {
    let total: f64 = values.iter().map(|v| v.max(0.0)).sum();
    let count = values.iter().filter(|v| **v > 0.0).count();
    if total <= 0.0 || count == 0 {
        return vec![None; values.len()];
    }
    // Never let the gaps eat more than half the bar.
    let gap = gap.min(rect.width() / (2.0 * count as f32)).max(0.0);
    let usable = (rect.width() - gap * (count - 1) as f32).max(0.0);
    let spare = usable - min_w * count as f32;
    let mut x = rect.left();
    let mut seen = 0;
    values
        .iter()
        .map(|value| {
            if *value <= 0.0 {
                return None;
            }
            seen += 1;
            let w = if spare < 0.0 {
                usable / count as f32
            } else {
                min_w + spare * (*value / total) as f32
            };
            let right = if seen == count { rect.right() } else { x + w };
            let part = Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom()));
            x = right + gap;
            Some(part)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar() -> Rect {
        Rect::from_min_max(pos2(10.0, 0.0), pos2(210.0, 12.0))
    }

    #[test]
    fn slivers_do_not_spill_past_the_bar() {
        let mut values = vec![0.5_f64; 10];
        values.push(1000.0);
        let rects = segment_rects(bar(), &values, 2.0, 2.0);
        let drawn: Vec<Rect> = rects.iter().flatten().copied().collect();
        assert_eq!(drawn.len(), 11);
        let last = drawn.last().unwrap();
        assert!(last.right() <= bar().right() + 0.01);
        assert!((last.right() - bar().right()).abs() < 0.01);
        for pair in drawn.windows(2) {
            assert!(pair[0].right() <= pair[1].left() + 0.01, "{pair:?}");
        }
        assert!(drawn.iter().all(|r| r.width() >= 2.0 - 0.01));
    }

    #[test]
    fn empty_values_have_no_rect() {
        let rects = segment_rects(bar(), &[0.0, 5.0, -1.0, 5.0], 2.0, 2.0);
        assert!(rects[0].is_none() && rects[2].is_none());
        assert!(rects[1].is_some() && rects[3].is_some());
        assert!(
            segment_rects(bar(), &[0.0, 0.0], 2.0, 2.0)
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn too_many_segments_share_the_bar_equally() {
        let rects = segment_rects(bar(), &[1.0; 150], 2.0, 2.0);
        let last = rects.last().unwrap().unwrap();
        assert!((last.right() - bar().right()).abs() < 0.01);
        assert!(last.width() >= 0.0);
    }
}
