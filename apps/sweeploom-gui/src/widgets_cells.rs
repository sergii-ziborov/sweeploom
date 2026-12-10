//! One grammar for every grid: the Activity heatmap, the Layout cluster map and the Space map's
//! hatch (frozen, Add-on M0, section 3.5 of the spec). Disks Activity (D4) and Layout (D3) are the
//! callers, so dead-code warnings are off for the module.
#![allow(dead_code)]

use eframe::egui::{Color32, CornerRadius, Pos2, Rect, Shadow, Stroke, StrokeKind, Ui, pos2};

use crate::theme;

/// Steps of every ramp.
pub const STEPS: usize = 6;

/// What a cell is filled with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellFill {
    /// No data: `inset`, never a ramp color.
    None,
    /// Not measured or unallocated: `inset` with a 45° hatch.
    Hatch,
    /// A magnitude step 0..6 of the sequential ramp. Zero is step 0, so zero is not "no data".
    Step(usize),
    /// A load step 0..6 of the CPU load scale.
    Load(usize),
    /// A categorical color (classes). Never mixed with a ramp in one grid.
    Color(Color32),
}

/// Color of magnitude step `step`: six quantized colors from `lerp(inset, seq(1.0), 0.18)` to
/// `seq(1.0)`.
#[must_use]
pub fn ramp(ui: &Ui, step: usize) -> Color32 {
    let top = theme::seq(ui, 1.0);
    let bottom = theme::lerp(theme::inset(ui), top, 0.18);
    theme::lerp(bottom, top, step.min(STEPS - 1) as f32 / (STEPS - 1) as f32)
}

/// Magnitude step of `value` against `max`. `None` for a missing value; zero is step 0.
#[must_use]
pub fn ramp_step(value: Option<f32>, max: f32) -> Option<usize> {
    let value = value?;
    if max <= 0.0 || !value.is_finite() {
        return Some(0);
    }
    Some(
        ((value / max).clamp(0.0, 1.0) * STEPS as f32)
            .floor()
            .min((STEPS - 1) as f32) as usize,
    )
}

/// Load step of a percentage: 0 to under 17 %, then every 1/6 up to 100 %.
#[must_use]
pub fn load_step(percent: f32) -> usize {
    ((percent / 100.0).clamp(0.0, 1.0) * STEPS as f32)
        .floor()
        .min((STEPS - 1) as f32) as usize
}

/// Legend entries `(step, label)` for a ramp over `0..=max`; `label` formats a value in real units.
#[must_use]
pub fn legend_steps(max: f32, label: impl Fn(f32) -> String) -> Vec<(usize, String)> {
    (0..STEPS)
        .map(|step| {
            let (from, to) = (
                max * step as f32 / STEPS as f32,
                max * (step + 1) as f32 / STEPS as f32,
            );
            (step, format!("{} to {}", label(from), label(to)))
        })
        .collect()
}

fn radius(rect: Rect) -> u8 {
    if rect.width().min(rect.height()) < 8.0 {
        1
    } else {
        2
    }
}

/// Paint one cell. Radius 2 (1 under 8 pt); the caller leaves the 1 to 3 pt gap.
pub fn paint_cell(ui: &Ui, rect: Rect, fill: CellFill) {
    let color = match fill {
        CellFill::None | CellFill::Hatch => theme::inset(ui),
        CellFill::Step(step) => ramp(ui, step),
        CellFill::Load(step) => theme::load(
            ui,
            (step.min(STEPS - 1) as f32 + 0.5) / STEPS as f32 * 100.0,
        ),
        CellFill::Color(color) => color,
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius(rect)), color);
    if fill == CellFill::Hatch {
        paint_hatch(ui, rect);
    }
}

/// A 45° hatch with a 6-pt step: 1-pt `border_strong` at half alpha, clipped to `rect`.
pub fn paint_hatch(ui: &Ui, rect: Rect) {
    let stroke = Stroke::new(1.0_f32, theme::border_strong(ui).gamma_multiply(0.5));
    let painter = ui.painter().with_clip_rect(rect);
    let (w, h) = (rect.width(), rect.height());
    let mut offset = 0.0;
    while offset < w + h {
        let from: Pos2 = pos2(rect.left() + offset, rect.top());
        let to: Pos2 = pos2(rect.left() + offset - h, rect.bottom());
        painter.line_segment([from, to], stroke);
        offset += 6.0;
    }
}

/// Hover: a 1.5-pt outline in the text color.
pub fn hover_outline(ui: &Ui, rect: Rect) {
    let stroke = Stroke::new(1.5_f32, ui.visuals().text_color());
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(radius(rect)),
        stroke,
        StrokeKind::Outside,
    );
}

/// Selection: a 2-pt accent outline and an 8-pt soft glow.
pub fn select_outline(ui: &Ui, rect: Rect) {
    let corner = CornerRadius::same(radius(rect));
    let glow = Shadow {
        offset: [0, 0],
        blur: 8,
        spread: 0,
        color: theme::accent().gamma_multiply(0.35),
    };
    ui.painter().add(glow.as_shape(rect, corner));
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(2.0_f32, theme::accent()),
        StrokeKind::Outside,
    );
}

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Context, Id, LayerId, Order, RawInput, UiBuilder};

    use super::*;
    use crate::prefs::ThemeMode;

    fn luma(color: Color32) -> f32 {
        0.2126 * f32::from(color.r())
            + 0.7152 * f32::from(color.g())
            + 0.0722 * f32::from(color.b())
    }

    fn with_ui<R>(mode: ThemeMode, f: impl FnOnce(&Ui) -> R) -> R {
        let ctx = Context::default();
        theme::apply(&ctx, mode, 1.0);
        let mut result = None;
        let mut once = Some(f);
        let _ = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(f) = once.take() {
                    result = Some(f(ui));
                }
            });
        });
        result.expect("the closure ran")
    }

    #[test]
    fn the_ramp_has_six_distinct_steps_with_monotonic_luminance_in_dark_and_light() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let lumas: Vec<f32> =
                with_ui(mode, |ui| (0..STEPS).map(|s| luma(ramp(ui, s))).collect());
            let rising = lumas.windows(2).all(|w| w[1] > w[0]);
            let falling = lumas.windows(2).all(|w| w[1] < w[0]);
            assert!(rising || falling, "{mode:?}: {lumas:?}");
        }
    }

    #[test]
    fn zero_is_the_first_step_and_missing_is_the_inset() {
        assert_eq!(ramp_step(Some(0.0), 100.0), Some(0));
        assert_eq!(ramp_step(None, 100.0), None);
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            with_ui(mode, |ui| {
                assert_ne!(ramp(ui, 0), theme::inset(ui), "{mode:?}")
            });
        }
    }

    #[test]
    fn values_quantize_into_six_steps_and_clamp() {
        let steps: Vec<_> = [0.0, 16.0, 17.0, 50.0, 99.9, 100.0, 500.0]
            .into_iter()
            .map(|v| ramp_step(Some(v), 100.0).unwrap())
            .collect();
        assert_eq!(steps, [0, 0, 1, 3, 5, 5, 5]);
        assert_eq!(ramp_step(Some(5.0), 0.0), Some(0));
        assert_eq!(
            [0.0, 20.0, 50.0, 99.0, 100.0, 140.0].map(load_step),
            [0, 1, 3, 5, 5, 5]
        );
    }

    #[test]
    fn the_legend_names_each_step_in_real_units() {
        let legend = legend_steps(60.0, |v| format!("{v:.0} MB/s"));
        assert_eq!(legend.len(), 6);
        assert_eq!(legend[0], (0, "0 MB/s to 10 MB/s".to_owned()));
        assert_eq!(legend[5].1, "50 MB/s to 60 MB/s");
    }

    #[test]
    fn every_fill_paints_and_the_outlines_paint_inside_a_frame() {
        let rect = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(20.0, 12.0));
        let ctx = Context::default();
        theme::apply(&ctx, ThemeMode::Dark, 1.0);
        let out = ctx.run(RawInput::default(), |ctx| {
            let mut ui = Ui::new(
                ctx.clone(),
                Id::new("cells"),
                UiBuilder::new().layer_id(LayerId::new(Order::Foreground, Id::new("cells"))),
            );
            for fill in [
                CellFill::None,
                CellFill::Hatch,
                CellFill::Step(3),
                CellFill::Load(5),
                CellFill::Color(Color32::RED),
            ] {
                paint_cell(&ui, rect, fill);
            }
            hover_outline(&ui, rect);
            select_outline(&ui, rect);
            let _ = &mut ui;
        });
        assert!(out.shapes.len() >= 8, "{}", out.shapes.len());
        assert_eq!(
            (
                radius(rect),
                radius(Rect::from_min_size(Pos2::ZERO, egui::vec2(6.0, 6.0)))
            ),
            (2, 1)
        );
    }
}
