//! Memory, disk and workload numbers for the Overview cards.

use eframe::egui;

use super::super::session_pressure;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::Segment;
pub(super) fn memory_segments(app: &SweepLoomApp, ui: &egui::Ui) -> (String, Vec<Segment>) {
    let Some(snapshot) = &app.snapshot else {
        return ("—".into(), Vec::new());
    };
    let memory = snapshot.memory;
    let available = memory
        .available_bytes
        .max(memory.total_bytes.saturating_sub(memory.used_bytes));
    let in_use = memory.total_bytes.saturating_sub(available);
    let hogs = session_pressure::heaviest(app);
    let mut segments = Vec::new();
    let mut attributed = 0_u64;
    for (index, hog) in hogs.iter().take(4).enumerate() {
        let scaled = (hog.share.clamp(0.0, 1.0) as f64 * in_use as f64) as u64;
        attributed = attributed.saturating_add(scaled);
        segments.push(Segment {
            label: hog.title.clone(),
            value: scaled as f64,
            detail: format!("{} RSS", format_bytes(hog.rss)),
            // Ranked sessions: one hue, darker = larger (ordinal, not identity).
            color: theme::seq(ui, 1.0 - index as f32 * 0.22),
        });
    }
    segments.push(Segment {
        label: "Other in use".into(),
        value: in_use.saturating_sub(attributed) as f64,
        detail: format_bytes(in_use.saturating_sub(attributed)),
        color: theme::series_rest(ui),
    });
    segments.push(Segment {
        label: "Available".into(),
        value: available as f64,
        detail: format_bytes(available),
        color: theme::inset(ui),
    });
    (
        format!(
            "{} in use of {}",
            format_bytes(in_use),
            format_bytes(memory.total_bytes)
        ),
        segments,
    )
}

pub(super) fn disk_segments(app: &SweepLoomApp, ui: &egui::Ui) -> (String, Vec<Segment>) {
    let Some((mount, total, avail)) = app.volumes.first() else {
        return ("No volume information".into(), Vec::new());
    };
    let used = total.saturating_sub(*avail);
    let review = crate::screens::review_bytes(app);
    let reclaim = review.map_or(0, |(bytes, _)| bytes.min(used));
    let review = review.filter(|(bytes, _)| *bytes > 0);
    let mut segments = vec![Segment {
        label: "Used".into(),
        value: used.saturating_sub(reclaim) as f64,
        detail: format_bytes(used.saturating_sub(reclaim)),
        color: theme::series(ui, 0),
    }];
    if let Some((_, complete)) = review {
        segments.push(Segment {
            label: "Project output".into(),
            value: reclaim as f64,
            detail: crate::format::format_bytes_bound(reclaim, complete),
            color: theme::series(ui, 1),
        });
    }
    segments.push(Segment {
        label: "Free".into(),
        value: *avail as f64,
        detail: format_bytes(*avail),
        color: theme::inset(ui),
    });
    (
        format!(
            "{} free of {} on {}",
            format_bytes(*avail),
            format_bytes(*total),
            crate::format::short_path(mount)
        ),
        segments,
    )
}

/// One measured location from the saved scans.
pub(super) struct Place {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub delta: Option<i128>,
    /// Unix ms of the measurement. `None` for rows that are not from a saved scan.
    pub measured_at: Option<u64>,
}

impl Place {
    /// Hover text: the full path, and how old the measurement is.
    pub(super) fn hover(&self, now_ms: u64) -> String {
        match self.measured_at {
            Some(at) => format!("{}\nmeasured {}", self.path, crate::format::ago(now_ms, at)),
            None => self.path.clone(),
        }
    }
}

type Candidate<'a> = (&'a std::path::Path, u64, Option<i128>, u64);

/// Largest measured locations from saved scans, at most `limit`. Nested paths
/// count once. A folder that no longer exists is skipped, whatever it once weighed.
pub(super) fn largest(app: &SweepLoomApp, limit: usize) -> Vec<Place> {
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
        top.push((path, bytes, series.delta().map(|(d, _)| d), latest.at));
        top.sort_by_key(|(_, b, ..)| std::cmp::Reverse(*b));
        top.truncate(limit);
    }
    let mut places: Vec<Place> = top
        .into_iter()
        .map(|(path, bytes, delta, at)| Place {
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
            })
            .collect();
    }
    places
}
const WORKLOADS: [&str; 5] = [
    "AI agents",
    "Dev servers & builds",
    "MCP servers",
    "Browsers",
    "Apps & other",
];

fn workload(kind: sweeploom_core::SessionKind) -> usize {
    use sweeploom_core::SessionKind as K;
    match kind {
        K::DevServer | K::Build | K::TestRunner | K::LanguageServer => 1,
        K::Mcp => 2,
        K::Browser => 3,
        _ if kind.is_agent() => 0,
        _ => 4,
    }
}

/// RSS summed per workload family. Fixed order and colors.
pub(super) fn workload_segments(app: &SweepLoomApp, ui: &egui::Ui) -> (String, Vec<Segment>) {
    let mut sums = [0_u64; WORKLOADS.len()];
    for session in &app.sessions {
        let slot = &mut sums[workload(session.kind)];
        *slot = slot.saturating_add(session.rss_bytes);
    }
    let total: u64 = sums.iter().sum();
    let segments = WORKLOADS
        .iter()
        .zip(sums)
        .enumerate()
        .filter(|(_, (_, bytes))| *bytes > 0)
        .map(|(index, (label, bytes))| Segment {
            label: (*label).to_owned(),
            value: bytes as f64,
            detail: format_bytes(bytes),
            // Categorical slots 2–5 keep blue free for the ranked bar above.
            color: if index == 4 {
                theme::series_rest(ui)
            } else {
                theme::series(ui, index + 1)
            },
        })
        .collect();
    (
        format!("{} RSS across sessions", format_bytes(total)),
        segments,
    )
}

#[cfg(test)]
#[path = "overview_board_tests.rs"]
mod tests;
