//! Read and write rates as one graph: read an `Info` area, write a `Caution` line.

use eframe::egui::{self, Align2, FontId, Rect, RichText, Stroke, pos2, vec2};

use super::facts;
use super::io_series::{Series, WINDOW_S};
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::fit::Tier;

/// Plot height per tier.
fn plot_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 72.0,
        Tier::Compact => 56.0,
        Tier::Tight => 40.0,
    }
}

/// Title row, legend, peak, and the plot. Below the roomiest tier the
/// explanation moves into a help mark and the "collecting" note into the row.
pub(super) fn draw(ui: &mut egui::Ui, series: &Series, tier: Tier, note: &str) {
    heading(ui, series, (tier != Tier::Roomy).then_some(note));
    ui.add_space(theme::XS);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), plot_height(tier)),
        egui::Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, theme::RADIUS, theme::inset(ui));
    let plot = rect.shrink2(vec2(6.0, 6.0));
    if series.read.len() < 2 {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Collecting…",
            FontId::proportional(12.5),
            theme::muted(ui),
        );
        return;
    }
    // Less than five minutes of data fills only the right part of the plot.
    let share = (series.span / WINDOW_S).clamp(0.05, 1.0) as f32;
    let covered = Rect::from_min_max(
        pos2(plot.right() - plot.width() * share, plot.top()),
        plot.max,
    );
    let top = (series.peak * 1.15).max(1.0);
    let read = theme::tone(ui, Tone::Info);
    widgets::paint_dual_series(
        ui,
        covered,
        &series.read,
        &series.write,
        top,
        read.gamma_multiply(0.32),
        theme::tone(ui, Tone::Caution),
    );
    ui.painter().hline(
        plot.x_range(),
        plot.bottom(),
        Stroke::new(1.0_f32, theme::card_stroke(ui).color),
    );
    if series.span < WINDOW_S - 1.0 && tier == Tier::Roomy {
        ui.add_space(2.0);
        widgets::caption(
            ui,
            format!(
                "Collecting… {} of 5 min",
                facts::age(std::time::Duration::from_secs_f64(series.span))
            ),
        );
    }
}

fn heading(ui: &mut egui::Ui, series: &Series, help: Option<&str>) {
    widgets::row(ui, 20.0, |ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        ui.label(RichText::new("I/O, last 5 min").size(13.5).strong());
        legend(ui, Tone::Info, "read", true);
        legend(ui, Tone::Caution, "write", false);
        if let Some(help) = help {
            widgets::info_mark(ui, help);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if series.peak > 0.0 {
                widgets::caption(ui, format!("peak {}", facts::rate(f64::from(series.peak))));
            }
        });
    });
}

fn legend(ui: &mut egui::Ui, tone: Tone, label: &str, area: bool) {
    let color = theme::tone(ui, tone);
    let (swatch, _) = ui.allocate_exact_size(vec2(14.0, 10.0), egui::Sense::hover());
    if area {
        ui.painter()
            .rect_filled(swatch, 2.0, color.gamma_multiply(0.5));
        ui.painter()
            .hline(swatch.x_range(), swatch.top(), Stroke::new(1.5_f32, color));
    } else {
        ui.painter().hline(
            swatch.x_range(),
            swatch.center().y,
            Stroke::new(2.0_f32, color),
        );
    }
    ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
}
