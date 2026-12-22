//! Coverage, affected dependencies and fixes in an OSV report.

use std::collections::HashSet;

use std::path::Path;

use eframe::egui::{self, RichText};
use egui_extras::Column;
use sweeploom_osv::{Hit, Report};

use crate::widgets::{self, StatTile, TileViz, Tone};

/// `base` is the folder that was checked; "Used in" names projects relative to it.
pub(super) fn show(ui: &mut egui::Ui, report: &Report, base: &Path) {
    let (affected, with_fixes, ids) = counts(report);
    let ratio = |n: usize, total: usize| (n as f32 / total.max(1) as f32).min(1.0);
    let cards = [
        (
            "Versions checked",
            report.checked,
            "OSV coverage",
            Tone::Neutral,
            TileViz::None,
        ),
        (
            "Affected versions",
            affected,
            "Matching dependencies",
            Tone::Caution,
            TileViz::Meter(ratio(affected, report.checked)),
        ),
        (
            "Advisories",
            ids,
            "Distinct records",
            Tone::Neutral,
            TileViz::None,
        ),
        (
            "Versions with fixes",
            with_fixes,
            "OSV lists a fix",
            Tone::Ok,
            TileViz::Meter(ratio(with_fixes, affected)),
        ),
    ];
    let tight = widgets::fit::page_tier(ui.ctx()) == widgets::fit::Tier::Tight;
    let tiles = cards.map(|(label, value, caption, tone, viz)| StatTile {
        icon: None,
        label: label.into(),
        value: value.to_string(),
        sub: caption.into(),
        tone,
        viz: if tight { TileViz::None } else { viz },
    });
    widgets::stat_row(ui, &tiles, 130.0);
    if report.partial {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Partial result: some packages were not checked. See the notes below.",
        );
    }
    notes(ui, &report.notes);
    if report.checked == 0 {
        ui.strong("No packages checked");
    } else if report.hits.is_empty() {
        ui.label("OSV returned no advisories for the checked versions.");
    } else {
        table(ui, &report.hits, base);
    }
}

/// Scan diagnostics get a bounded block so they cannot displace the results.
fn notes(ui: &mut egui::Ui, notes: &[String]) {
    if notes.is_empty() {
        return;
    }
    // Reserve the table and the vertical gaps around this separate scroll block.
    let table = widgets::fit::TABLE_MIN + widgets::fit::TABLE_HEAD + 40.0 + 2.0 * crate::theme::SM;
    let height = (ui.available_height() - table).clamp(0.0, 80.0);
    if height < 1.0 {
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("osv-scan-notes")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for note in notes {
                widgets::caption(ui, note);
            }
        });
}

fn counts(report: &Report) -> (usize, usize, usize) {
    let mut affected = HashSet::new();
    let mut fixes = HashSet::new();
    let mut ids = HashSet::new();
    for hit in &report.hits {
        let dependency = (&hit.ecosystem, &hit.package, &hit.version);
        affected.insert(dependency);
        if !hit.fixed.is_empty() {
            fixes.insert(dependency);
        }
        ids.insert(&hit.id);
    }
    (affected.len(), fixes.len(), ids.len())
}

fn table(ui: &mut egui::Ui, hits: &[Hit], base: &Path) {
    let height = widgets::table_scroll_height(ui);
    widgets::table(ui, "osv-report")
        .striped(true)
        .resizable(false)
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .column(Column::remainder().at_least(110.0).clip(true))
        .column(Column::exact(95.0).clip(true))
        .column(Column::remainder().at_least(115.0).clip(true))
        .column(Column::exact(65.0).clip(true))
        .column(Column::exact(132.0).clip(true))
        .header(28.0, |mut header| {
            for title in [
                "Dependency",
                "Installed",
                "OSV fix versions",
                "Severity",
                "Advisory",
            ] {
                header.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(widgets::TABLE_ROW, hits.len(), |mut row| {
                let hit = &hits[row.index()];
                row.col(|ui| {
                    text(ui, &hit.package, package_tip(hit, base));
                });
                row.col(|ui| text(ui, &hit.version, hit.version.clone()));
                row.col(|ui| {
                    let versions = if hit.fixed.is_empty() {
                        if hit.detailed {
                            "No fix listed"
                        } else {
                            "Details unavailable"
                        }
                        .into()
                    } else {
                        hit.fixed.join(", ")
                    };
                    text(ui, &versions, versions.clone());
                });
                row.col(|ui| {
                    let severity = if hit.severity.is_empty() {
                        "—"
                    } else {
                        &hit.severity
                    };
                    ui.label(severity);
                });
                row.col(|ui| {
                    ui.hyperlink_to(
                        RichText::new(&hit.id),
                        format!("https://osv.dev/vulnerability/{}", hit.id),
                    )
                    .on_hover_text(&hit.summary);
                });
            });
        });
}

/// Ecosystem, source and summary, then the projects that use this version.
fn package_tip(hit: &Hit, base: &Path) -> String {
    let mut tip = format!("{} · {}\n{}", hit.ecosystem, hit.source, hit.summary);
    if !hit.used_in.is_empty() {
        tip.push_str(&format!(
            "\nUsed in: {}",
            super::job::used_in(&hit.used_in, base)
        ));
    }
    tip
}

fn text(ui: &mut egui::Ui, label: &str, tip: String) {
    ui.add(egui::Label::new(label).truncate())
        .on_hover_text(tip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_counts_unique_versions_and_advisories() {
        let mut a = Hit {
            package: "example".into(),
            version: "1.0.0".into(),
            ecosystem: "npm".into(),
            source: "package-lock.json".into(),
            id: "OSV-1".into(),
            summary: String::new(),
            severity: String::new(),
            fixed: vec!["1.0.1".into()],
            detailed: true,
            used_in: vec![],
            ..Hit::default()
        };
        let mut hits = vec![a.clone()];
        a.id = "OSV-2".into();
        hits.push(a.clone());
        a.version = "0.9.0".into();
        a.fixed.clear();
        hits.push(a);
        let report = Report {
            checked: 10,
            hits,
            notes: vec![],
            partial: false,
        };
        assert_eq!(counts(&report), (2, 1, 2));
    }

    #[test]
    fn the_package_tooltip_lists_the_projects_that_use_it() {
        let mut hit = Hit {
            package: "example".into(),
            version: "1.0.0".into(),
            ecosystem: "npm".into(),
            source: "package-lock.json".into(),
            id: "OSV-1".into(),
            summary: "Bad".into(),
            severity: String::new(),
            fixed: vec![],
            detailed: true,
            used_in: vec![],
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
    fn scan_notes_do_not_push_the_scrolling_table_off_the_page() {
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
            used_in: vec![],
            ..Hit::default()
        };
        let report = Report {
            checked: 40,
            hits: vec![hit; 40],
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
            assert!(fit.trailing, "the report must end in its scrolling table");
        }
    }
}
