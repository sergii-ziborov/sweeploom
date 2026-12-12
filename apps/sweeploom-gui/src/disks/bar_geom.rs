//! Geometry of the disk bar: where each partition segment sits. Pure, so it is tested without a
//! window. Owner: D3.

/// Smallest width of any partition segment, in points: EFI (100 to 260 MB) and MSR (16 MB) stay
/// clickable next to a terabyte volume.
pub(crate) const MIN_SEG: f32 = 28.0;

/// Gap between two segments, in points.
pub(crate) const GAP: f32 = 2.0;

/// `(x offset, width)` of every size across `width`.
///
/// Widths are proportional to the sizes, except that none is narrower than `min`; the points a
/// tiny segment takes are paid by the larger ones. A zero size gets width 0 and takes no gap. The
/// segments and gaps never add up to more than `width`. When even `min` for each does not fit,
/// the width is shared equally.
pub(crate) fn spans(sizes: &[u64], width: f32, min: f32, gap: f32) -> Vec<(f32, f32)> {
    let shown: Vec<usize> = (0..sizes.len()).filter(|&at| sizes[at] > 0).collect();
    let mut widths = vec![0.0_f32; sizes.len()];
    if !shown.is_empty() {
        let room = (width - gap * (shown.len() - 1) as f32).max(0.0);
        share(sizes, &shown, room, min, &mut widths);
    }
    let mut x = 0.0;
    let mut placed = false;
    sizes
        .iter()
        .zip(widths)
        .map(|(&size, w)| {
            if size == 0 {
                return (x, 0.0);
            }
            if placed {
                x += gap;
            }
            placed = true;
            let at = x;
            x += w;
            (at, w)
        })
        .collect()
}

/// Share `room` between `shown` in proportion to their sizes, none below `min`.
fn share(sizes: &[u64], shown: &[usize], room: f32, min: f32, widths: &mut [f32]) {
    if min * shown.len() as f32 >= room {
        let each = room / shown.len() as f32;
        shown.iter().for_each(|&at| widths[at] = each);
        return;
    }
    let mut pinned = vec![false; sizes.len()];
    loop {
        let free: Vec<usize> = shown.iter().copied().filter(|&at| !pinned[at]).collect();
        let left = room - min * (shown.len() - free.len()) as f32;
        let total: f64 = free.iter().map(|&at| sizes[at] as f64).sum();
        let mut again = false;
        for &at in &free {
            let w = left * (sizes[at] as f64 / total) as f32;
            if w < min {
                pinned[at] = true;
                again = true;
            } else {
                widths[at] = w;
            }
        }
        if !again {
            break;
        }
    }
    shown
        .iter()
        .filter(|&&at| pinned[at])
        .for_each(|&at| widths[at] = min);
}

/// Round tick positions for a scale line under a bar of `size` bytes: about `want` ticks at
/// multiples of 1, 2 or 5 times a power of ten of `unit` bytes, each as a share 0 to 1.
pub(crate) fn ticks(size: u64, unit: u64, want: usize) -> Vec<(f32, u64)> {
    if size == 0 || unit == 0 || want == 0 {
        return Vec::new();
    }
    let units = size as f64 / unit as f64;
    let raw = units / want as f64;
    let power = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|candidate| *candidate >= raw * 0.7)
        .unwrap_or(10.0 * power);
    let mut out = Vec::new();
    let mut at = 0.0;
    while at < units {
        let bytes = (at * unit as f64) as u64;
        out.push((bytes as f32 / size as f32, bytes));
        at += step;
    }
    out
}
