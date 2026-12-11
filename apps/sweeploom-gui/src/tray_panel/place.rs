//! Where the tray panel goes (D.3). Pure: no window, no OS call.
//!
//! The panel sits against the taskbar edge next to the tray icon, centred on the click (or on the
//! icon when the pointer is elsewhere), and is clamped fully inside the monitor's work area.

use eframe::egui::Vec2;

pub(crate) use sweeploom_oskit::PxRect;
pub(crate) use sweeploom_oskit::monitor::Monitor;

/// A point in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PxPos {
    pub x: i32,
    pub y: i32,
}

/// Gap between the panel and the taskbar edge or the work-area border, in pixels.
pub(crate) const MARGIN: i32 = 8;

/// The side of the screen the taskbar is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

const fn right(rect: PxRect) -> i32 {
    rect.x + rect.w
}

const fn bottom(rect: PxRect) -> i32 {
    rect.y + rect.h
}

/// True when `pos` lies inside `rect` (edges inclusive on the left and top).
pub(crate) const fn contains(rect: PxRect, pos: PxPos) -> bool {
    pos.x >= rect.x && pos.x < right(rect) && pos.y >= rect.y && pos.y < bottom(rect)
}

const fn center(rect: PxRect) -> PxPos {
    PxPos {
        x: rect.x + rect.w / 2,
        y: rect.y + rect.h / 2,
    }
}

/// Where the panel is anchored: the cursor when it lies on the icon (a mouse click), else the
/// icon's centre (keyboard activation, or tray-icon's cursor position being elsewhere).
pub(crate) const fn anchor_of(icon: PxRect, cursor: PxPos) -> PxPos {
    if contains(icon, cursor) {
        cursor
    } else {
        center(icon)
    }
}

/// The taskbar edge: where the work area is smaller than the monitor. Bottom when nothing differs.
pub(crate) fn edge_of(mon: &Monitor) -> Edge {
    let (full, work) = (mon.full, mon.work);
    let gaps = [
        (bottom(full) - bottom(work), Edge::Bottom),
        (work.y - full.y, Edge::Top),
        (work.x - full.x, Edge::Left),
        (right(full) - right(work), Edge::Right),
    ];
    let mut best = (0, Edge::Bottom);
    for (gap, edge) in gaps {
        if gap > best.0 {
            best = (gap, edge);
        }
    }
    best.1
}

fn clamp(value: i32, low: i32, high: i32) -> i32 {
    // `high < low` happens when the panel is larger than the space: keep the low edge.
    value.min(high).max(low)
}

/// The panel's rectangle in physical pixels.
///
/// `size_pt` is the panel in points, `zoom` the app's interface scale and `mon.scale` the
/// monitor's DPI scale. The result is never larger than the work area.
pub(crate) fn place(
    icon: PxRect,
    cursor: PxPos,
    size_pt: Vec2,
    zoom: f32,
    mon: &Monitor,
) -> PxRect {
    let factor = mon.scale * zoom;
    let work = mon.work;
    let w = ((size_pt.x * factor).round() as i32).min(work.w);
    let h = ((size_pt.y * factor).round() as i32).min(work.h);
    let anchor = anchor_of(icon, cursor);
    let (x, y) = match edge_of(mon) {
        Edge::Bottom => (anchor.x - w / 2, bottom(work) - MARGIN - h),
        Edge::Top => (anchor.x - w / 2, work.y + MARGIN),
        Edge::Left => (work.x + MARGIN, anchor.y - h / 2),
        Edge::Right => (right(work) - MARGIN - w, anchor.y - h / 2),
    };
    // Keep the margin along the edge when there is room, then fit inside the work area.
    let x = clamp(x, work.x + MARGIN, right(work) - MARGIN - w);
    let y = clamp(y, work.y + MARGIN, bottom(work) - MARGIN - h);
    PxRect {
        x: clamp(x, work.x, right(work) - w),
        y: clamp(y, work.y, bottom(work) - h),
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> PxRect {
        PxRect { x, y, w, h }
    }

    fn mon(full: PxRect, work: PxRect, scale: f32) -> Monitor {
        Monitor { full, work, scale }
    }

    /// A 1920x1080 monitor at `(x, y)` with a taskbar of 48 px on `edge`.
    fn screen(x: i32, y: i32, edge: Edge, scale: f32) -> Monitor {
        let full = rect(x, y, 1920, 1080);
        let work = match edge {
            Edge::Bottom => rect(x, y, 1920, 1032),
            Edge::Top => rect(x, y + 48, 1920, 1032),
            Edge::Left => rect(x + 48, y, 1872, 1080),
            Edge::Right => rect(x, y, 1872, 1080),
        };
        mon(full, work, scale)
    }

    fn assert_inside(placed: PxRect, work: PxRect) {
        assert!(
            placed.x >= work.x && placed.y >= work.y,
            "{placed:?} in {work:?}"
        );
        assert!(right(placed) <= right(work) && bottom(placed) <= bottom(work));
    }

    #[test]
    fn the_edge_is_where_the_work_area_shrinks() {
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            assert_eq!(edge_of(&screen(0, 0, edge, 1.0)), edge);
        }
        let none = mon(rect(0, 0, 100, 100), rect(0, 0, 100, 100), 1.0);
        assert_eq!(edge_of(&none), Edge::Bottom);
    }

    #[test]
    fn a_bottom_taskbar_puts_the_panel_above_it_centred_on_the_click() {
        let m = screen(0, 0, Edge::Bottom, 1.0);
        let icon = rect(1700, 1040, 24, 40);
        let placed = place(
            icon,
            PxPos { x: 1710, y: 1060 },
            vec2(340.0, 444.0),
            1.0,
            &m,
        );
        assert_eq!((placed.w, placed.h), (340, 444));
        assert_eq!(placed.y, 1032 - MARGIN - 444);
        assert_eq!(placed.x, 1710 - 170);
        assert_inside(placed, m.work);
    }

    #[test]
    fn a_click_near_the_right_corner_is_clamped_with_the_margin() {
        let m = screen(0, 0, Edge::Bottom, 1.0);
        let icon = rect(1890, 1040, 24, 40);
        let placed = place(
            icon,
            PxPos { x: 1915, y: 1050 },
            vec2(340.0, 400.0),
            1.0,
            &m,
        );
        assert_eq!(right(placed), 1920 - MARGIN);
    }

    #[test]
    fn top_left_and_right_taskbars_mirror_the_bottom_one() {
        let icon = rect(900, 4, 24, 40);
        let top = screen(0, 0, Edge::Top, 1.0);
        let placed = place(icon, PxPos { x: 910, y: 20 }, vec2(340.0, 300.0), 1.0, &top);
        assert_eq!(placed.y, 48 + MARGIN);
        assert_inside(placed, top.work);
        let left = screen(0, 0, Edge::Left, 1.0);
        let icon = rect(4, 500, 40, 24);
        let placed = place(
            icon,
            PxPos { x: 20, y: 510 },
            vec2(340.0, 300.0),
            1.0,
            &left,
        );
        assert_eq!(placed.x, 48 + MARGIN);
        assert_eq!(placed.y, 510 - 150);
        let right_side = screen(0, 0, Edge::Right, 1.0);
        let icon = rect(1880, 500, 40, 24);
        let placed = place(
            icon,
            PxPos { x: 1900, y: 510 },
            vec2(340.0, 300.0),
            1.0,
            &right_side,
        );
        assert_eq!(right(placed), 1872 - MARGIN);
        assert_inside(placed, right_side.work);
    }

    #[test]
    fn scale_and_zoom_multiply_the_size() {
        for scale in [1.0, 1.5, 2.0] {
            let m = screen(0, 0, Edge::Bottom, scale);
            let icon = rect(1700, 1040, 24, 40);
            let placed = place(
                icon,
                PxPos { x: 1710, y: 1050 },
                vec2(340.0, 300.0),
                1.0,
                &m,
            );
            assert_eq!(placed.w, (340.0 * scale).round() as i32);
            assert_eq!(placed.h, (300.0 * scale).round() as i32);
            assert_inside(placed, m.work);
        }
        let m = screen(0, 0, Edge::Bottom, 1.5);
        let icon = rect(1700, 1040, 24, 40);
        let placed = place(
            icon,
            PxPos { x: 1710, y: 1050 },
            vec2(340.0, 300.0),
            1.2,
            &m,
        );
        assert_eq!(placed.w, 612);
    }

    #[test]
    fn a_second_monitor_at_negative_coordinates_works() {
        let m = screen(-1920, -1080, Edge::Bottom, 1.5);
        let icon = rect(-100, -40, 24, 40);
        let placed = place(icon, PxPos { x: -90, y: -20 }, vec2(340.0, 444.0), 1.0, &m);
        assert_inside(placed, m.work);
        assert!(placed.x < 0 && placed.y < 0);
        let at_corner = place(
            rect(-1918, -1075, 24, 40),
            PxPos { x: -1915, y: -1060 },
            vec2(340.0, 444.0),
            1.0,
            &m,
        );
        assert_eq!(at_corner.x, -1920 + MARGIN);
        assert_inside(at_corner, m.work);
    }

    #[test]
    fn a_cursor_outside_the_icon_anchors_on_the_icon_centre() {
        let m = screen(0, 0, Edge::Bottom, 1.0);
        let icon = rect(1000, 1040, 24, 40);
        let far = place(icon, PxPos { x: 200, y: 200 }, vec2(340.0, 300.0), 1.0, &m);
        assert_eq!(far.x, 1012 - 170);
        let on_icon = place(
            icon,
            PxPos { x: 1012, y: 1060 },
            vec2(340.0, 300.0),
            1.0,
            &m,
        );
        assert_eq!(far, on_icon);
    }

    #[test]
    fn a_panel_taller_than_the_work_area_is_shrunk_and_clamped() {
        let m = screen(0, 0, Edge::Bottom, 2.0);
        let icon = rect(1700, 1040, 24, 40);
        let placed = place(
            icon,
            PxPos { x: 1710, y: 1050 },
            vec2(340.0, 700.0),
            1.0,
            &m,
        );
        assert_eq!(placed.h, 1032);
        assert_eq!(placed.y, 0);
        assert_inside(placed, m.work);
    }
}
