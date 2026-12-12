//! Largest measured locations (moved from `overview_board.rs`) and the Disk › Locations tab.

use eframe::egui;

use super::kit;
use super::rows::{AppRow, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::Tone;
use crate::widgets;
/// One measured location from the saved scans.
pub(crate) struct Place {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub delta: Option<i128>,
    /// Unix ms of the measurement. `None` for rows that are not from a saved scan.
    pub measured_at: Option<u64>,
    /// The scan series it came from, for History › Disk scans.
    pub source: Option<crate::scan_history::Source>,
}

impl Place {
    /// Hover text: the full path, and how old the measurement is.
    pub(crate) fn hover(&self, now_ms: u64) -> String {
        match self.measured_at {
            Some(at) => format!("{}\nmeasured {}", self.path, crate::format::ago(now_ms, at)),
            None => self.path.clone(),
        }
    }
}

type Candidate<'a> = (
    &'a std::path::Path,
    u64,
    Option<i128>,
    u64,
    crate::scan_history::Source,
);

/// Largest measured locations from saved scans, at most `limit`. Nested paths
/// count once. A folder that no longer exists is skipped, whatever it once weighed.
pub(crate) fn largest(app: &SweepLoomApp, limit: usize) -> Vec<Place> {
    let mut top: Vec<Candidate<'_>> = Vec::new();
    for series in app.scan_history.series() {
        let latest = series.latest();
        let bytes = latest.usage.bytes;
        if top.len() == limit && top.last().is_some_and(|(_, b, ..)| *b >= bytes) {
            continue;
        }
        let path = series.path.as_path();
        if top
            .iter()
            .any(|(p, ..)| p.starts_with(path) || path.starts_with(p))
        {
            continue;
        }
        // Only a candidate that would make the list is checked, and the answer is cached.
        if !app.scan_history.still_there(series) {
            continue;
        }
        top.push((
            path,
            bytes,
            series.delta().map(|(d, _)| d),
            latest.at,
            series.source,
        ));
        top.sort_by_key(|(_, b, ..)| std::cmp::Reverse(*b));
        top.truncate(limit);
    }
    let mut places: Vec<Place> = top
        .into_iter()
        .map(|(path, bytes, delta, at, source)| Place {
            source: Some(source),
            name: crate::format::tilde(path, &app.locations.home),
            path: path.display().to_string(),
            bytes,
            delta,
            measured_at: Some(at),
        })
        .collect();
    if places.is_empty() {
        // Nothing saved yet: the biggest things Cleanup already found.
        let mut rows: Vec<_> = app.review.iter().collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.candidate.logical_bytes));
        places = rows
            .into_iter()
            .take(limit)
            .map(|row| Place {
                name: crate::format::row_caption(&row.title),
                path: row.candidate.path.display().to_string(),
                bytes: row.candidate.logical_bytes,
                delta: None,
                measured_at: None,
                source: None,
            })
            .collect();
    }
    places
}

/// Disk › Locations: every measured place with its size, change and how old the number is.
pub(super) fn locations(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let places = largest(app, 50);
    if places.is_empty() {
        kit::empty(
            ui,
            "Nothing measured yet. Scan a folder in Cleanup › Explorer.",
        );
        ui.add_space(kit::GAP);
        if widgets::link_chip(ui, "Open Explorer ›").clicked() {
            app.go(crate::nav::Dest::Explorer);
        }
        return;
    }
    let now = crate::scan_history::now_ms();
    let total: u64 = places.iter().map(|p| p.bytes).sum();
    let selected = app.vitals.view.selected.and_then(|i| places.get(i));
    let mut reveal = None;
    widgets::row(ui, 24.0, |ui| {
        widgets::caption(
            ui,
            format!(
                "{} places, {} measured · nested folders count once · click a row for its scans",
                places.len(),
                format_bytes(total)
            ),
        );
        if let Some(place) = selected {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::link_chip(ui, &crate::platform::reveal_label()).clicked() {
                    reveal = Some(std::path::PathBuf::from(&place.path));
                }
            });
        }
    });
    if let Some(path) = reveal {
        app.reveal_paths(&[path]);
    }
    ui.add_space(kit::GAP);
    let focus = match app.vitals.focus() {
        Some(super::Focus::Path(path)) => Some(path.display().to_string()),
        _ => None,
    };
    if app.vitals.view.selected.is_none() {
        app.vitals.view.selected = places.iter().position(|p| Some(&p.path) == focus.as_ref());
        app.vitals.view.scroll = app.vitals.view.selected;
    }
    let rows: Vec<AppRow> = places
        .iter()
        .map(|p| AppRow {
            subject: None,
            title: p.name.clone(),
            cells: vec![
                format_bytes(p.bytes),
                format!("{:.1} %", p.bytes as f64 * 100.0 / total.max(1) as f64),
                p.delta
                    .map_or_else(|| "—".to_owned(), crate::scan_history::signed_bytes),
                p.measured_at.map_or_else(
                    || "from Cleanup".to_owned(),
                    |at| format!("measured {}", crate::format::ago(now, at)),
                ),
            ],
            tone: p.delta.map_or(
                Tone::Neutral,
                |d| if d > 0 { Tone::Caution } else { Tone::Ok },
            ),
            spark: Vec::new(),
            hover: p.hover(now),
        })
        .collect();
    let cols = [
        ("Size", 84.0),
        ("Share", 64.0),
        ("Change", 90.0),
        ("Age", 140.0),
    ];
    let picked = app_table(
        app,
        ui,
        "vitals-places",
        &cols,
        &rows,
        crate::inspect::InspectTab::Overview,
    );
    if let Some(place) = picked.and_then(|i| places.get(i)) {
        app.disk_history_selected = place
            .source
            .map(|s| (s, std::path::PathBuf::from(&place.path)));
        app.go(crate::nav::Dest::DiskScans);
    }
}
