//! Pointer interactions for the timeline.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Rect};

use super::binning::Bins;
use super::hover::REACH;
use super::{resume, seek};
use crate::app::SweepLoomApp;

/// A release this close to the right end goes back to live.
const HEAD_REACH: f32 = 8.0;

fn time_of(ms: u64) -> SystemTime {
    // Frames have finer precision than the chart's millisecond coordinates.
    UNIX_EPOCH + Duration::from_millis(ms) + Duration::from_nanos(999_999)
}

/// Clicks and drags on the track.
pub(super) fn act(
    ui: &egui::Ui,
    app: &mut SweepLoomApp,
    (response, id): (&egui::Response, egui::Id),
    bins: &Bins,
    (inner, subject): (Rect, Option<(f32, f32)>),
) {
    let Some(pos) = response
        .interact_pointer_pos()
        .or_else(|| ui.input(|input| input.pointer.latest_pos()))
    else {
        return;
    };
    let frac = (pos.x - inner.left()) / inner.width().max(1.0);
    let last = id.with("last-seek");
    if response.drag_stopped_by(egui::PointerButton::Primary) {
        let target = bins.ms_at(frac);
        let previous = ui.data_mut(|data| {
            let previous = data.get_temp::<u64>(last);
            data.remove::<u64>(last);
            previous
        });
        if pos.x >= inner.right() - HEAD_REACH {
            resume(app);
        } else if previous != Some(target) {
            seek(app, time_of(target));
        }
    } else if response.clicked_by(egui::PointerButton::Primary) {
        let col = (pos.x - inner.left()).max(0.0) as usize;
        let on_underline = pos.y >= inner.bottom() - 6.0;
        let first = subject
            .filter(|(from, _)| {
                on_underline && (inner.left() + from * inner.width() - pos.x).abs() <= 6.0
            })
            .map(|(from, _)| bins.ms_at(from));
        let marker = (pos.y <= inner.top() + super::track::LANE + 2.0)
            .then(|| bins.marker_near(col, REACH).map(|event| event.at_ms))
            .flatten();
        seek(
            app,
            time_of(first.or(marker).unwrap_or_else(|| bins.ms_at(frac))),
        );
    } else if response.dragged_by(egui::PointerButton::Primary) {
        let target = bins.ms_at(frac);
        if ui.data(|data| data.get_temp::<u64>(last)) != Some(target) {
            ui.data_mut(|data| data.insert_temp(last, target));
            seek(app, time_of(target));
        }
    }
}
