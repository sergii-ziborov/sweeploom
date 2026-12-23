//! Fixed analytics and filters above a virtualized OSV results surface.

use std::path::Path;

use eframe::egui;
use sweeploom_osv::{Hit, Report, Severity};

use super::explorer::{ExplorerState, Grouping, severity_label};
use crate::widgets;

#[path = "advisories_chart.rs"]
mod chart;

/// `base` is the folder that was checked; grouping and details never rescan it.
pub(super) fn show(ui: &mut egui::Ui, report: &Report, base: &Path, state: &mut ExplorerState) {
    let summary = super::explorer::summary(&report.hits);
    counters(ui, report, &summary);
    chart::show(ui, &summary);
    toolbar(ui, report, state);
    let rows = super::explorer::rows(&report.hits, base, state);
    if rows.is_empty() {
        empty(ui, report, state);
    } else {
        widgets::fit::trailing(ui, 0.0, |ui, _| {
            super::result_rows::show(ui, &rows, state, base);
        });
    }
    super::detail::show(ui.ctx(), &mut state.selected);
}

fn counters(ui: &mut egui::Ui, report: &Report, summary: &super::explorer::Summary) {
    ui.horizontal_wrapped(|ui| {
        for (label, value) in [
            ("Versions checked", report.checked),
            ("Vulnerabilities", summary.vulnerabilities),
            ("Unmaintained", summary.unmaintained),
            ("Folders", summary.folders),
        ] {
            ui.label(format!("{label}: {value}"));
            ui.separator();
        }
        if report.partial {
            ui.colored_label(ui.visuals().warn_fg_color, "Partial result");
        }
    });
}

fn diagnostics(ui: &mut egui::Ui, report: &Report) {
    if report.notes.is_empty() {
        return;
    }
    let button = widgets::button(ui, &format!("Diagnostics ({})", report.notes.len()), true);
    egui::Popup::menu(&button).show(|ui| {
        ui.set_width(420.0);
        egui::ScrollArea::vertical()
            .id_salt("osv-scan-notes")
            .max_height(180.0)
            .show(ui, |ui| {
                for note in &report.notes {
                    widgets::caption(ui, note);
                }
            });
    });
}

fn toolbar(ui: &mut egui::Ui, report: &Report, state: &mut ExplorerState) {
    widgets::toolbar(ui, |ui| {
        egui::ComboBox::from_id_salt("osv-grouping")
            .selected_text(match state.grouping {
                Grouping::Folders => "By folder",
                Grouping::Packages => "By package",
                Grouping::Severity => "By severity",
            })
            .width(116.0)
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (Grouping::Folders, "By folder"),
                    (Grouping::Packages, "By package"),
                    (Grouping::Severity, "By severity"),
                ] {
                    ui.selectable_value(&mut state.grouping, value, label);
                }
            });
        diagnostics(ui, report);
        let width = (ui.available_width() - 290.0).clamp(100.0, 300.0);
        widgets::search_field(ui, &mut state.search, "Search findings", width);
        egui::ComboBox::from_id_salt("osv-severity-filter")
            .selected_text(state.severity.map_or("All severities", severity_label))
            .width(118.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.severity, None, "All severities");
                for value in [
                    Severity::Critical,
                    Severity::High,
                    Severity::Medium,
                    Severity::Low,
                    Severity::Unknown,
                ] {
                    ui.selectable_value(&mut state.severity, Some(value), severity_label(value));
                }
            });
        if widgets::button(ui, "Clear", filters_active(state)).clicked() {
            clear_filters(state);
        }
    });
}

fn empty(ui: &mut egui::Ui, report: &Report, state: &mut ExplorerState) {
    ui.add_space(crate::theme::MD);
    if report.checked == 0 {
        ui.strong("No packages checked");
    } else if report.hits.is_empty() {
        ui.label("OSV returned no advisories for the checked versions.");
    } else {
        ui.label("No findings match the current search and severity filter.");
        if ui.button("Clear filters").clicked() {
            clear_filters(state);
        }
    }
}

fn filters_active(state: &ExplorerState) -> bool {
    !state.search.trim().is_empty() || state.severity.is_some()
}

fn clear_filters(state: &mut ExplorerState) {
    state.search.clear();
    state.severity = None;
}

/// Ecosystem, source and summary, then the projects that use this version.
pub(super) fn package_tip(hit: &Hit, base: &Path) -> String {
    let mut tip = format!("{} · {}\n{}", hit.ecosystem, hit.source, hit.summary);
    if !hit.used_in.is_empty() {
        tip.push_str(&format!(
            "\nUsed in: {}",
            super::job::used_in(&hit.used_in, base)
        ));
    }
    tip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_tooltip_lists_the_projects_that_use_it() {
        let mut hit = Hit {
            package: "example".into(),
            version: "1.0.0".into(),
            ecosystem: "npm".into(),
            source: "package-lock.json".into(),
            id: "OSV-1".into(),
            summary: "Bad".into(),
            detailed: true,
            ..Hit::default()
        };
        let base = std::path::Path::new("/work");
        assert_eq!(package_tip(&hit, base), "npm · package-lock.json\nBad");
        hit.used_in = vec![base.join("repoA"), base.join("repoB")];
        assert_eq!(
            package_tip(&hit, base),
            "npm · package-lock.json\nBad\nUsed in: repoA, repoB"
        );
    }

    #[test]
    fn a_large_report_keeps_fixed_charts_and_a_scrolling_results_surface() {
        let hit = Hit {
            package: "example".into(),
            version: "1.0.0".into(),
            ecosystem: "npm".into(),
            source: "package-lock.json".into(),
            id: "OSV-1".into(),
            summary: "Bad".into(),
            severity: "High".into(),
            fixed: vec!["1.0.1".into()],
            detailed: true,
            ..Hit::default()
        };
        let report = Report {
            checked: 2_000,
            hits: (0..2_000)
                .map(|index| Hit {
                    id: format!("OSV-{index}"),
                    used_in: vec![Path::new("/work").join(format!("repo-{}", index % 50))],
                    ..hit.clone()
                })
                .collect(),
            notes: (0..30).map(|n| format!("Scan note {n}")).collect(),
            partial: true,
        };
        let mut app = crate::app::for_layout_tests();
        app.nav = crate::nav::Nav::Watch;
        app.watch.set_view(crate::watch::WatchView::Packages);
        app.advisory.folder = "/work".into();
        app.advisory.report = Some(report);
        for size in [egui::vec2(880.0, 600.0), egui::vec2(1802.0, 1107.0)] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..egui::RawInput::default()
                };
                let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, &mut app));
            }
            let fit = widgets::fit::last(&ctx).expect("page fit");
            assert!(!fit.fallback && fit.overflow <= 1.0, "{size:?}: {fit:?}");
            assert!(fit.trailing, "the report must end in its scrolling results");
        }
    }
}
