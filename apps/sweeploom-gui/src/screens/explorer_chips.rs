//! The filter chips above the Explorer table, each with the size its matches add up to.

use eframe::egui;

use super::explorer_filter::Filter;
use crate::app::SweepLoomApp;
use crate::format::format_bytes_bound;
use crate::{theme, widgets};

/// Chip text: the name, and the size of its matches when the saved scan has some.
/// A part the scan did not split out makes the size a lower bound (`\u{2265} 29.3 GB`).
pub(super) fn label(app: &SweepLoomApp, filter: Filter) -> String {
    let sized = match filter {
        Filter::All => None,
        Filter::Tool(pane) => app
            .native_cleanup
            .tool_bytes(pane)
            .map(|bytes| (bytes, true)),
        _ => app
            .native_cleanup
            .index()
            .and_then(|index| index.totals.get(&filter).copied()),
    };
    match sized {
        Some((bytes, complete)) if bytes > 0 => {
            format!("{} {}", filter.label(), format_bytes_bound(bytes, complete))
        }
        _ => filter.label().to_owned(),
    }
}

/// One row of chips. Picking one only changes what the table shows.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let chips = Filter::chips();
    let labels: Vec<String> = chips.iter().map(|filter| label(app, *filter)).collect();
    let options: Vec<(Filter, &str)> = chips
        .iter()
        .copied()
        .zip(labels.iter().map(String::as_str))
        .collect();
    let mut on = app.native_cleanup.filter();
    if widgets::segmented_wrap(ui, &mut on, &options) {
        app.pick_filter(on);
    }
    ui.add_space(theme::SM);
}
