//! The Overview's CPU card: one band of vertical bars per core group. Its
//! height depends on the tier only, never on the core count.

use eframe::egui::{self, Rect, RichText, Sense, vec2};

use super::Pick;
use crate::theme;
use crate::vitals::{Focus, Tab, Vital};
use crate::widgets::fit::Tier;
use crate::widgets::{self, cpu_cores::CoreHistory};

const GROUP_GAP: f32 = 4.0;
const LABEL_W: f32 = 100.0;
const MAX_BAR_W: f32 = 72.0;

/// Height of the bar area per tier.
fn area(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 64.0,
        Tier::Compact => 40.0,
        Tier::Tight => 28.0,
    }
}

/// Title, summary and the bars. A click on a bar opens CPU › Cores on that core; anywhere else on
/// the card opens CPU › Overview.
pub(super) fn card(ui: &mut egui::Ui, cores: &CoreHistory, tier: Tier) -> Option<Pick> {
    let summary = format!("{} · last {} s", cores.summary(), cores.total.len());
    let mut picked = None;
    widgets::card(ui, |ui| {
        let whole = ui.interact(ui.max_rect(), ui.id().with("cpu-card"), Sense::click());
        if widgets::pointer(whole)
            .on_hover_text("Open CPU details")
            .clicked()
        {
            picked = Some(Pick::Vital(Vital::Cpu, None, Focus::None));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        if tier == Tier::Tight {
            widgets::row(ui, 28.0, |ui| {
                ui.spacing_mut().item_spacing.x = theme::LG;
                let title = RichText::new("CPU cores").size(15.5).strong();
                ui.add_sized([LABEL_W, 28.0], egui::Label::new(title).truncate())
                    .on_hover_text(&summary);
                if let Some(core) = bars(ui, cores, area(tier), 0.0) {
                    picked = Some(Pick::Vital(Vital::Cpu, Some(Tab::Cores), Focus::Core(core)));
                }
            });
            return;
        }
        widgets::row(ui, 20.0, |ui| {
            ui.label(RichText::new("CPU cores").size(15.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::caption(ui, &summary);
            });
        });
        ui.add_space(theme::SM);
        if let Some(core) = bars(ui, cores, area(tier), LABEL_W) {
            picked = Some(Pick::Vital(Vital::Cpu, Some(Tab::Cores), Focus::Core(core)));
        }
    });
    picked
}

/// Bars for every core in `height`. `label` is the width of the group labels
/// on the left; 0 hides them. Returns the core whose bar was clicked.
fn bars(ui: &mut egui::Ui, cores: &CoreHistory, height: f32, label: f32) -> Option<usize> {
    if cores.cores.is_empty() {
        widgets::caption(ui, "Per-core load appears after the second sample.");
        return None;
    }
    let mut clicked = None;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let groups = cores.groups();
    let band = (height - GROUP_GAP * (groups.len() - 1) as f32) / groups.len() as f32;
    let widest = groups
        .iter()
        .map(|(_, items)| items.len())
        .max()
        .unwrap_or(1);
    let left = rect.left() + if label > 0.0 { label + theme::SM } else { 0.0 };
    let room = (rect.right() - left).max(24.0);
    // Merge cores into buckets when a bar would be thinner than 3 pt.
    let bucket = ((widest as f32 * 5.0) / room).ceil().max(1.0) as usize;
    let count = widest.div_ceil(bucket);
    let gap = if room / count as f32 > 12.0 { 3.0 } else { 2.0 };
    let bar_w = ((room - gap * (count - 1) as f32) / count as f32).min(MAX_BAR_W);
    for (row, (name, items)) in groups.iter().enumerate() {
        let top = rect.top() + row as f32 * (band + GROUP_GAP);
        if label > 0.0 {
            group_label(
                ui,
                Rect::from_min_size(egui::pos2(rect.left(), top), vec2(label, band)),
                name,
                items,
                cores,
            );
        }
        for (slot, chunk) in items.chunks(bucket).enumerate() {
            let x = left + slot as f32 * (bar_w + gap);
            let at = Rect::from_min_size(egui::pos2(x, top), vec2(bar_w, band));
            if let Some(core) = bar(ui, at, chunk, cores) {
                clicked = Some(core);
            }
        }
    }
    clicked
}

fn group_label(
    ui: &mut egui::Ui,
    at: Rect,
    name: &str,
    items: &[(String, usize)],
    cores: &CoreHistory,
) {
    let avg = items.iter().map(|(_, i)| cores.now(*i)).sum::<f32>() / items.len().max(1) as f32;
    let ink = ui.visuals().text_color();
    let painter = ui.painter().with_clip_rect(at);
    let mut y = at.top();
    if at.height() >= 34.0 {
        let title = painter.text(
            egui::pos2(at.left(), y),
            egui::Align2::LEFT_TOP,
            name,
            egui::FontId::proportional(12.5),
            ink,
        );
        y = title.bottom() + 2.0;
    }
    let text = format!("{} · avg {avg:.0} %", items.len());
    painter.text(
        egui::pos2(at.left(), y),
        egui::Align2::LEFT_TOP,
        text,
        egui::FontId::proportional(12.0),
        theme::muted(ui),
    );
}

/// One bar for a bucket of cores: the busiest one decides the fill. Returns it when clicked.
fn bar(
    ui: &mut egui::Ui,
    at: Rect,
    chunk: &[(String, usize)],
    cores: &CoreHistory,
) -> Option<usize> {
    let busiest = chunk
        .iter()
        .map(|(_, i)| *i)
        .max_by(|a, b| cores.now(*a).total_cmp(&cores.now(*b)))
        .unwrap_or(chunk[0].1);
    let now = cores.now(busiest);
    let response =
        widgets::pointer(ui.interact(at, ui.id().with(("core-bar", chunk[0].1)), Sense::click()));
    ui.painter().rect_filled(at, 3.0, theme::inset(ui));
    let filled = (at.height() * (now / 100.0).clamp(0.0, 1.0)).max(2.0);
    let fill = Rect::from_min_max(egui::pos2(at.left(), at.bottom() - filled), at.max);
    ui.painter().rect_filled(fill, 3.0, theme::load(ui, now));
    response
        .on_hover_text(tip(chunk, cores))
        .clicked()
        .then_some(busiest)
}

fn tip(chunk: &[(String, usize)], cores: &CoreHistory) -> String {
    let lines: Vec<String> = chunk
        .iter()
        .map(|(label, index)| {
            let series = cores.cores.get(*index);
            let (avg, peak, n) = series.map_or((0.0, 0.0, 0), |s| {
                let sum: f32 = s.iter().sum();
                (
                    sum / s.len().max(1) as f32,
                    s.iter().copied().fold(0.0_f32, f32::max),
                    s.len(),
                )
            });
            format!(
                "Core {label} · {:.0} % now · avg {avg:.0} % · peak {peak:.0} % · last {n} samples",
                cores.now(*index)
            )
        })
        .collect();
    lines.join("\n")
}
