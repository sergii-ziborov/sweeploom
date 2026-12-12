//! Sessions grouped by workload family (moved from `overview_board.rs`): memory for the Overview
//! card and the Memory modal, CPU for the CPU modal.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::Segment;

/// Families in a fixed order and color.
pub(crate) const WORKLOADS: [&str; 5] = [
    "AI agents",
    "Dev servers & builds",
    "MCP servers",
    "Browsers",
    "Apps & other",
];

/// The family of a session kind.
pub(crate) fn workload(kind: sweeploom_core::SessionKind) -> usize {
    use sweeploom_core::SessionKind as K;
    match kind {
        K::DevServer | K::Build | K::TestRunner | K::LanguageServer => 1,
        K::Mcp => 2,
        K::Browser => 3,
        _ if kind.is_agent() => 0,
        _ => 4,
    }
}

fn segments(ui: &egui::Ui, sums: [f64; 5], detail: impl Fn(f64) -> String) -> Vec<Segment> {
    WORKLOADS
        .iter()
        .zip(sums)
        .enumerate()
        .filter(|(_, (_, value))| *value > 0.0)
        .map(|(index, (label, value))| Segment {
            label: (*label).to_owned(),
            value,
            detail: detail(value),
            // Categorical slots 2–5 keep blue free for the ranked bar above.
            color: if index == 4 {
                theme::series_rest(ui)
            } else {
                theme::series(ui, index + 1)
            },
        })
        .collect()
}

/// RSS summed per workload family. Fixed order and colors.
pub(crate) fn workload_segments(app: &SweepLoomApp, ui: &egui::Ui) -> (String, Vec<Segment>) {
    let mut sums = [0.0_f64; WORKLOADS.len()];
    for session in &app.sessions {
        sums[workload(session.kind)] += session.rss_bytes as f64;
    }
    let total: f64 = sums.iter().sum();
    (
        format!("{} RSS across sessions", format_bytes(total as u64)),
        segments(ui, sums, |v| format_bytes(v as u64)),
    )
}

/// CPU summed per workload family (percent of one core, as sessions report it).
pub(crate) fn cpu_segments(
    app: &SweepLoomApp,
    ui: &egui::Ui,
    cores: usize,
) -> (String, Vec<Segment>) {
    let mut sums = [0.0_f64; WORKLOADS.len()];
    for session in &app.sessions {
        sums[workload(session.kind)] += f64::from(session.cpu_percent.max(0.0));
    }
    let total: f64 = sums.iter().sum();
    let label = |v: f64| crate::format::cpu_percent_label(v as f32, cores);
    (
        format!("{} across sessions", label(total)),
        segments(ui, sums, label),
    )
}
