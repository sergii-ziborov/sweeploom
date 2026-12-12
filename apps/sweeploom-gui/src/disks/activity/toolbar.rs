//! The toolbar: the disk picker (chips, or a combo on a narrow window), the range control and the
//! cadence dot with its explanation.

use std::time::Duration;

use eframe::egui::{self, Align, Layout, Sense, Stroke, vec2};

use super::api::chip_label;
use super::series::Range;
use crate::app::SweepLoomApp;
use crate::metrics_gate::Who;
use crate::theme::{self, Tone};
use crate::widgets;

/// Below this width the chips become a combo.
const CHIPS_MIN_W: f32 = 760.0;
/// Height of the row.
pub(super) const HEIGHT: f32 = 32.0;

const EXPLAIN: &str = "SweepLoom reads the disks' own counters once a second while this tab is open \
and once a minute otherwise. History stays on this computer; blank cells mean SweepLoom was not \
running.";

/// The cadence now: "1 s", "1 min", or `None` while paused.
pub(super) fn cadence(every: Option<Duration>) -> Option<String> {
    let secs = every?.as_secs();
    Some(if secs < 60 {
        format!("{secs} s")
    } else {
        format!("{} min", secs / 60)
    })
}

/// `(series key, label)` of every disk, in recorder order.
fn choices(app: &SweepLoomApp) -> Vec<(String, String)> {
    app.disks
        .activity
        .series
        .iter()
        .map(|rings| (rings.key.clone(), chip_label(app, rings)))
        .collect()
}

/// Draw the toolbar.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let disks = choices(app);
    let every = app.gate.interval(Who::Disks);
    let wide = ui.available_width() >= CHIPS_MIN_W;
    let state = &mut app.disks.activity.ui;
    widgets::row(ui, HEIGHT, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let current = state
            .disk
            .as_ref()
            .and_then(|key| disks.iter().position(|(k, _)| k == key));
        if disks.len() > 1 {
            if let Some(picked) = disk_picker(ui, &disks, current, wide) {
                state.disk = picked.map(|i| disks[i].0.clone());
            }
        } else if let Some((_, label)) = disks.first() {
            ui.label(egui::RichText::new(label).color(theme::muted(ui)));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            widgets::info_mark(ui, EXPLAIN);
            cadence_dot(ui, every);
            let mut range = state.range;
            let options = [
                (Range::Live, "Live 60 s"),
                (Range::Day, "24 h"),
                (Range::Week, "7 days"),
            ];
            if widgets::segmented(ui, &mut range, &options) {
                state.set_range(range);
            }
        });
    });
}

/// Chips or a combo. `Some(None)` is All disks, `Some(Some(i))` disk `i`, `None` no change.
fn disk_picker(
    ui: &mut egui::Ui,
    disks: &[(String, String)],
    current: Option<usize>,
    wide: bool,
) -> Option<Option<usize>> {
    // 0 is "All disks", n is disk n - 1.
    let mut index = current.map_or(0, |i| i + 1);
    let before = index;
    if wide {
        let mut options: Vec<(usize, &str)> = vec![(0, "All disks")];
        options.extend(
            disks
                .iter()
                .enumerate()
                .map(|(i, (_, l))| (i + 1, l.as_str())),
        );
        widgets::segmented(ui, &mut index, &options);
    } else {
        let text = if index == 0 {
            "All disks"
        } else {
            disks[index - 1].1.as_str()
        };
        egui::ComboBox::from_id_salt("disks-activity-disk")
            .selected_text(text)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut index, 0, "All disks");
                for (i, (_, label)) in disks.iter().enumerate() {
                    ui.selectable_value(&mut index, i + 1, label);
                }
            });
    }
    (index != before).then(|| index.checked_sub(1))
}

/// A filled dot and "1 s" while reading, a ring and "paused" while not.
fn cadence_dot(ui: &mut egui::Ui, every: Option<Duration>) {
    let text = cadence(every).unwrap_or_else(|| "paused".to_owned());
    let color = theme::tone(
        ui,
        if every.is_some() {
            Tone::Ok
        } else {
            Tone::Muted
        },
    );
    ui.label(
        egui::RichText::new(&text)
            .size(12.5)
            .color(theme::muted(ui)),
    );
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    if every.is_some() {
        ui.painter().circle_filled(rect.center(), 4.0, color);
    } else {
        ui.painter()
            .circle_stroke(rect.center(), 3.5, Stroke::new(1.5_f32, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cadence_reads_in_seconds_then_minutes() {
        assert_eq!(cadence(None), None);
        assert_eq!(
            cadence(Some(Duration::from_secs(1))).as_deref(),
            Some("1 s")
        );
        assert_eq!(
            cadence(Some(Duration::from_secs(8))).as_deref(),
            Some("8 s")
        );
        assert_eq!(
            cadence(Some(Duration::from_secs(60))).as_deref(),
            Some("1 min")
        );
        assert_eq!(
            cadence(Some(Duration::from_secs(120))).as_deref(),
            Some("2 min")
        );
    }
}
