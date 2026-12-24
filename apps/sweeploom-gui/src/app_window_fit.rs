//! Keep the restored main window inside the monitor's work area.

use eframe::egui::{self, Rect, ViewportCommand, pos2, vec2};
use sweeploom_oskit::{PxRect, monitor::Monitor};

fn fitted_id() -> egui::Id {
    egui::Id::new("sweeploom-main-window-fitted")
}

fn requested_frame_id() -> egui::Id {
    egui::Id::new("sweeploom-main-window-fit-frame")
}

/// Check again after the tray has resized the window to its fallback size.
pub(crate) fn request_fit(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        data.insert_temp(fitted_id(), false);
        data.insert_temp(requested_frame_id(), frame);
    });
}

/// Fit once native geometry is available. On Windows `monitor::at` supplies the
/// work area without the taskbar; other platforms keep eframe's native restore.
pub(crate) fn ensure(ctx: &egui::Context) {
    ensure_with(ctx, sweeploom_oskit::monitor::at);
}

fn ensure_with(ctx: &egui::Context, monitor_at: impl FnOnce(i32, i32) -> Option<Monitor>) {
    if ctx.data(|data| data.get_temp::<bool>(fitted_id()).unwrap_or(false)) {
        return;
    }
    let frame = ctx.cumulative_frame_nr();
    if ctx.data(|data| data.get_temp::<u64>(requested_frame_id())) == Some(frame) {
        // Viewport commands from leave_background reach native geometry next frame.
        ctx.request_repaint();
        return;
    }
    let (outer, inner, maximized, fullscreen) = ctx.input(|input| {
        let viewport = input.viewport();
        (
            viewport.outer_rect,
            viewport.inner_rect,
            viewport.maximized.unwrap_or(false),
            viewport.fullscreen.unwrap_or(false),
        )
    });
    if maximized || fullscreen {
        ctx.data_mut(|data| data.insert_temp(fitted_id(), true));
        return;
    }
    let (Some(outer), Some(inner)) = (outer, inner) else {
        ctx.request_repaint();
        return;
    };
    let scale = ctx.pixels_per_point();
    let outer = physical(outer, scale);
    let inner = physical(inner, scale);
    let monitor = monitor_at(outer.x + outer.w / 2, outer.y + outer.h / 2);
    ctx.data_mut(|data| data.insert_temp(fitted_id(), true));
    let Some(change) = monitor.and_then(|monitor| fit(outer, inner, monitor.work)) else {
        return;
    };
    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
        change.outer.x as f32 / scale,
        change.outer.y as f32 / scale,
    )));
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
        change.inner.w as f32 / scale,
        change.inner.h as f32 / scale,
    )));
}

fn physical(rect: Rect, scale: f32) -> PxRect {
    PxRect {
        x: (rect.left() * scale).round() as i32,
        y: (rect.top() * scale).round() as i32,
        w: (rect.width() * scale).round() as i32,
        h: (rect.height() * scale).round() as i32,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Change {
    outer: PxRect,
    inner: PxRect,
}

/// Fit the native outer frame while preserving its thickness around the content.
fn fit(outer: PxRect, inner: PxRect, work: PxRect) -> Option<Change> {
    let frame_w = outer.w - inner.w;
    let frame_h = outer.h - inner.h;
    let inner_w = inner.w.min(work.w - frame_w).max(1);
    let inner_h = inner.h.min(work.h - frame_h).max(1);
    let outer_w = inner_w + frame_w;
    let outer_h = inner_h + frame_h;
    let x = outer.x.min(work.x + work.w - outer_w).max(work.x);
    let y = outer.y.min(work.y + work.h - outer_h).max(work.y);
    let change = Change {
        outer: PxRect {
            x,
            y,
            w: outer_w,
            h: outer_h,
        },
        inner: PxRect {
            x: x + inner.x - outer.x,
            y: y + inner.y - outer.y,
            w: inner_w,
            h: inner_h,
        },
    };
    (change.outer != outer).then_some(change)
}

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Pos2, Rect, ViewportCommand, vec2};
    use sweeploom_oskit::{PxRect, monitor::Monitor};

    use super::{ensure_with, fit, request_fit};

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> PxRect {
        PxRect { x, y, w, h }
    }

    #[test]
    fn the_first_ready_frame_fits_once_until_another_restore_is_requested() {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.native_pixels_per_point = Some(1.25);
        viewport.outer_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1533.6, 925.6)));
        viewport.inner_rect = Some(Rect::from_min_size(
            Pos2::new(0.0, 32.0),
            vec2(1533.6, 893.6),
        ));
        let monitor = Monitor {
            full: rect(0, 0, 1920, 1200),
            work: rect(0, 0, 1920, 1140),
            scale: 1.25,
        };

        let out = ctx.run(input.clone(), |ctx| {
            ensure_with(ctx, |_, _| Some(monitor));
            ensure_with(ctx, |_, _| Some(monitor));
        });
        let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert_eq!(commands.len(), 2, "{commands:?}");
        assert!(commands.iter().any(|command| matches!(
            command,
            ViewportCommand::InnerSize(size) if (size.y - 880.0).abs() < 0.1
        )));
        assert!(commands.iter().any(|command| matches!(
            command,
            ViewportCommand::OuterPosition(pos) if *pos == Pos2::ZERO
        )));

        let out = ctx.run(input.clone(), |ctx| {
            request_fit(ctx);
            ensure_with(ctx, |_, _| Some(monitor));
        });
        assert!(
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .is_empty()
        );

        let out = ctx.run(input, |ctx| {
            ensure_with(ctx, |_, _| Some(monitor));
        });
        assert_eq!(
            out.viewport_output[&egui::ViewportId::ROOT].commands.len(),
            2
        );
    }

    #[test]
    fn a_restored_window_is_shrunk_above_the_taskbar() {
        // The screenshot case at 125% DPI: the native frame is 40 physical px,
        // while the work area ends 17 px above the restored outer window.
        let outer = rect(0, 0, 1917, 1157);
        let inner = rect(0, 40, 1917, 1117);
        let work = rect(0, 0, 1920, 1140);

        let change = fit(outer, inner, work).expect("the window must be fitted");

        assert_eq!(change.outer, rect(0, 0, 1917, 1140));
        assert_eq!(change.inner, rect(0, 40, 1917, 1100));
    }

    #[test]
    fn a_window_that_already_fits_is_left_untouched() {
        let outer = rect(100, 80, 1200, 800);
        let inner = rect(100, 120, 1200, 760);
        let work = rect(0, 0, 1920, 1140);

        assert_eq!(fit(outer, inner, work), None);
    }

    #[test]
    fn a_window_on_another_monitor_keeps_its_size_and_moves_inside() {
        let outer = rect(2100, -100, 1000, 800);
        let inner = rect(2100, -60, 1000, 760);
        let work = rect(1920, 0, 1920, 1080);

        let change = fit(outer, inner, work).expect("the position must be clamped");

        assert_eq!(change.outer, rect(2100, 0, 1000, 800));
        assert_eq!(change.inner, rect(2100, 40, 1000, 760));
    }
}
