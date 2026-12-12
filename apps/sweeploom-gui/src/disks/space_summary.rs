//! Space map: the summary card, one bar of where the bytes of the volume go. Owner: D3.
//!
//! Easy, Review, the three Keep classes, what the scan could not measure and free space add up
//! to the size of the volume. Not measured is the volume's used bytes minus what the scan saw.

use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, vec2};
use sweeploom_disks::SpaceClass;

use super::{TreeCache, tree};
use crate::app::SweepLoomApp;
use crate::disks::colors;
use crate::disks::view_state::VolRef;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::fixed_card;
use crate::theme::{self, Tone};
use crate::widgets::{self, Segment, fit::Tier};

/// Height of the card at a tier.
pub(super) const fn height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 92.0,
        Tier::Compact => 76.0,
        Tier::Tight => 56.0,
    }
}

/// Short name of a class in the legend.
const fn short(class: &SpaceClass) -> &'static str {
    match class {
        SpaceClass::Easy => "Easy",
        SpaceClass::Review => "Review",
        SpaceClass::Keep(sweeploom_disks::KeepWhy::System) => "System",
        SpaceClass::Keep(sweeploom_disks::KeepWhy::Apps) => "Apps",
        SpaceClass::Keep(sweeploom_disks::KeepWhy::UserData) => "Your files",
        SpaceClass::Free => "Free",
        SpaceClass::Unmeasured => "Not measured",
    }
}

/// The bar's slices, in class order.
pub(super) fn slices(ui: &egui::Ui, items: Vec<(SpaceClass, u64)>) -> Vec<(SpaceClass, Segment)> {
    items
        .into_iter()
        .map(|(class, bytes)| {
            let segment = Segment {
                label: short(&class).to_owned(),
                value: bytes as f64,
                detail: crate::format::format_bytes(bytes),
                color: colors::class_fill(ui, &class),
            };
            (class, segment)
        })
        .collect()
}

/// A rounded bar of slices, 2 pt apart, with a hatch on Not measured and a tooltip per slice.
fn bar(ui: &mut egui::Ui, slices: &[(SpaceClass, Segment)], height: f32) {
    let width = ui.available_width().max(40.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let total: f64 = slices.iter().map(|(_, s)| s.value).sum();
    let shown: Vec<&(SpaceClass, Segment)> = slices.iter().filter(|(_, s)| s.value > 0.0).collect();
    if total <= 0.0 {
        ui.painter().rect_filled(rect, 4.0, theme::inset(ui));
        return;
    }
    let room = rect.width() - 2.0 * shown.len().saturating_sub(1) as f32;
    let mut x = rect.left();
    let pointer = response.hover_pos();
    for (class, segment) in shown {
        let w = (room * (segment.value / total) as f32).max(2.0);
        let part = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, height));
        let hot = pointer.is_some_and(|pos| part.x_range().contains(pos.x));
        let fill = if hot {
            theme::lerp(segment.color, ui.visuals().text_color(), 0.18)
        } else {
            segment.color
        };
        ui.painter().rect_filled(part, 3.0, fill);
        if *class == SpaceClass::Unmeasured {
            widgets::cells::paint_hatch(ui, part);
        }
        if hot {
            let share = 100.0 * segment.value / total;
            response.clone().on_hover_ui_at_pointer(|ui| {
                ui.set_max_width(320.0);
                ui.strong(colors::class_label(class));
                ui.label(format!("{} \u{b7} {share:.0} %", segment.detail));
                ui.label(colors::class_help(class));
                if *class == SpaceClass::Unmeasured {
                    ui.label(
                        "Includes System Volume Information (restore points), which needs admin to measure.",
                    );
                }
            });
        }
        x += w + 2.0;
    }
}

/// The right end of the title row: Easy bytes and the way to Cleanup, as far as they fit.
fn title_extras(ui: &mut egui::Ui, easy: u64, acts: &mut Vec<Act>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui.available_width() >= 330.0 && widgets::link_chip(ui, "Open Cleanup").clicked() {
            acts.push(Act::OpenCleanup);
        }
        if ui.available_width() >= 150.0 {
            let size = crate::format::format_bytes(easy);
            let text = RichText::new(format!("Easy to delete {size}"))
                .strong()
                .color(theme::tone(ui, Tone::Ok));
            ui.label(text);
        }
    });
}
/// The card: title, the bar and the legend, by tier.
pub(super) fn card(
    ui: &mut egui::Ui,
    _app: &SweepLoomApp,
    cache: &TreeCache,
    found: &VolRef<'_>,
    tier: Tier,
    acts: &mut Vec<Act>,
) {
    let name = crate::disks::view_state::short_name(found.volume);
    let title = format!(
        "Where {} on {name} goes",
        crate::format::format_bytes(found.volume.total)
    );
    let slices = slices(ui, tree::summary(&cache.tree, found.volume));
    let segments: Vec<Segment> = slices.iter().map(|(_, s)| s.clone()).collect();
    let easy = cache.tree.totals.easy;
    let size = vec2(ui.available_width(), height(tier));
    fixed_card(ui, size, |ui| {
        ui.spacing_mut().item_spacing.y = if tier == Tier::Tight { 0.0 } else { 4.0 };
        match tier {
            Tier::Roomy => {
                widgets::row(ui, 22.0, |ui| {
                    ui.label(RichText::new(title).strong().size(14.0));
                    title_extras(ui, easy, acts);
                });
                bar(ui, &slices, 16.0);
                widgets::legend_line(ui, &segments);
            }
            Tier::Compact => {
                widgets::row(ui, 22.0, |ui| {
                    ui.label(RichText::new(title).strong().size(14.0));
                    widgets::legend_line(ui, &segments);
                });
                bar(ui, &slices, 14.0);
            }
            Tier::Tight => {
                bar(ui, &slices, 14.0);
                widgets::legend_line(ui, &segments);
            }
        }
    });
}
