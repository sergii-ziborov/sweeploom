//! What the Activity tab remembers between frames: the disk and range picked, the panes and the
//! heatmap's modes. Kept in the screen's state so shots and tests can set it directly.

use std::time::{Duration, Instant};

use super::Pane;
use super::heat_model::{Metric, Mode};
use super::series::Range;

/// How long the zoomed hour stays lit after a heatmap click.
pub(super) const FLASH: Duration = Duration::from_millis(1200);

/// The panes of the single bottom card on a short window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    /// The heatmap.
    #[default]
    Heat,
    /// A pane of the detail card.
    Pane(Pane),
}

/// The view state of the tab.
#[derive(Clone, Debug)]
pub(crate) struct UiState {
    /// The picked disk's series key; `None` is All disks.
    pub disk: Option<String>,
    /// Live, 24 h or 7 days.
    pub range: Range,
    /// The detail card's pane.
    pub pane: Pane,
    /// Last 7 days or Typical week.
    pub mode: Mode,
    /// Bytes or Busy.
    pub metric: Metric,
    /// The pane of the one card of a short window.
    pub tight: Tab,
    /// The 24 h range ends here (unix seconds) instead of now: set by a heatmap or chart click.
    pub day_end: Option<u32>,
    /// A zoomed hour (unix seconds of its start) and when the click happened.
    pub flash: Option<(u32, Instant)>,
    /// The volume of the Space pane (a mount); `None` is the first.
    pub volume: Option<String>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            disk: None,
            range: Range::Live,
            pane: Pane::Apps,
            mode: Mode::Last7,
            metric: Metric::Bytes,
            tight: Tab::Heat,
            day_end: None,
            flash: None,
            volume: None,
        }
    }
}

impl UiState {
    /// Show the 24 hours that end at `end`, lighting the hour that starts at `hour`.
    pub(super) fn zoom(&mut self, hour: u32, end: u32) {
        self.range = Range::Day;
        self.day_end = Some(end);
        self.flash = Some((hour, Instant::now()));
    }

    /// Pick a range from the toolbar: back to "ending now".
    pub(super) fn set_range(&mut self, range: Range) {
        self.range = range;
        self.day_end = None;
    }

    /// The flashing hour, while it still flashes: `(hour start, fade 1..0)`.
    pub(super) fn flashing(&self) -> Option<(u32, f32)> {
        let (hour, at) = self.flash?;
        let age = at.elapsed();
        (age < FLASH).then(|| (hour, 1.0 - age.as_secs_f32() / FLASH.as_secs_f32()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zoom_sets_the_day_and_a_range_pick_resets_it() {
        let mut ui = UiState::default();
        ui.zoom(3600, 7200);
        assert_eq!((ui.range, ui.day_end), (Range::Day, Some(7200)));
        assert_eq!(ui.flashing().map(|(h, _)| h), Some(3600));
        ui.set_range(Range::Day);
        assert_eq!(ui.day_end, None);
    }
}
