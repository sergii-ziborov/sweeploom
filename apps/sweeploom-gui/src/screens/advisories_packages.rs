//! Installed packages remain visible independently of OSV advisory filters.

use std::collections::{BTreeMap, HashMap, HashSet};

use eframe::egui;
use egui_extras::Column;
use sweeploom_osv::{Package, Report};

use crate::{theme, widgets};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Packages,
    Advisories,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Grouping {
    #[default]
    Ecosystem,
    Source,
    Flat,
}

#[derive(Default)]
pub(super) struct State {
    pub view: View,
    search: String,
    grouping: Grouping,
    collapsed: HashSet<String>,
}

#[derive(Clone, Debug)]
struct Row {
    key: String,
    group: Option<(String, usize)>,
    package: Option<Package>,
    advisories: usize,
}

/// A package row never depends on the advisory search or severity filter.
fn rows(report: &Report, state: &State) -> Vec<Row> {
    let query = state.search.trim().to_lowercase();
    let mut counts: HashMap<(&str, &str, &str), usize> = HashMap::new();
    for hit in &report.hits {
        *counts
            .entry((&hit.ecosystem, &hit.package, &hit.version))
            .or_default() += 1;
    }
    let mut groups: BTreeMap<String, Vec<Package>> = BTreeMap::new();
    for package in &report.packages {
        if !query.is_empty() && !matches(package, &query) {
            continue;
        }
        let group = match state.grouping {
            Grouping::Ecosystem => package.ecosystem.clone(),
            Grouping::Source => package.source.clone(),
            Grouping::Flat => String::new(),
        };
        groups.entry(group).or_default().push(package.clone());
    }
    let mut out = Vec::new();
    for (group, mut packages) in groups {
        packages.sort_by(|left, right| {
            (&left.name, &left.version, &left.ecosystem, &left.source).cmp(&(
                &right.name,
                &right.version,
                &right.ecosystem,
                &right.source,
            ))
        });
        let key = format!("package-group:{group}");
        if state.grouping != Grouping::Flat {
            out.push(Row {
                key: key.clone(),
                group: Some((group, packages.len())),
                package: None,
                advisories: 0,
            });
        }
        if state.collapsed.contains(&key) {
            continue;
        }
        out.extend(packages.into_iter().map(|package| {
            let advisories = counts
                .get(&(
                    package.ecosystem.as_str(),
                    package.name.as_str(),
                    package.version.as_str(),
                ))
                .copied()
                .unwrap_or(0);
            Row {
                key: format!(
                    "installed:{}:{}:{}",
                    package.ecosystem, package.name, package.version
                ),
                group: None,
                package: Some(package),
                advisories,
            }
        }));
    }
    out
}

fn matches(package: &Package, query: &str) -> bool {
    [
        &package.name,
        &package.version,
        &package.ecosystem,
        &package.source,
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(query))
}

/// Draw the installed-package inventory. Returns a package whose advisories were opened.
pub(super) fn show(ui: &mut egui::Ui, report: &Report, state: &mut State) -> Option<String> {
    toolbar(ui, report, state);
    let rows = rows(report, state);
    if rows.is_empty() {
        empty(ui, report, state);
        return None;
    }
    let mut toggle = None;
    let mut open = None;
    let height = widgets::table_scroll_height(ui);
    widgets::table(ui, "installed-packages")
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::click())
        .min_scrolled_height(height.min(80.0))
        .max_scroll_height(height)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().at_least(180.0).clip(true))
        .column(Column::exact(116.0).clip(true))
        .column(Column::exact(116.0).clip(true))
        .column(Column::exact(104.0).clip(true))
        .column(Column::exact(92.0).clip(true))
        .header(30.0, |mut header| {
            header.col(|ui| {
                ui.strong("Package");
            });
            header.col(|ui| {
                ui.strong("Version");
            });
            header.col(|ui| {
                ui.strong("Ecosystem");
            });
            header.col(|ui| {
                ui.strong("Source");
            });
            header.col(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.strong("Advisories");
                });
            });
        })
        .body(|body| {
            body.rows(widgets::TABLE_ROW, rows.len(), |mut row| {
                let Some(item) = rows.get(row.index()) else {
                    return;
                };
                if let Some((label, count)) = &item.group {
                    let folded = state.collapsed.contains(&item.key);
                    row.col(|ui| {
                        if widgets::disclose(ui, !folded, theme::accent()) {
                            toggle = Some(item.key.clone());
                        }
                        ui.strong(format!("{label} · {count}"));
                    });
                    for _ in 0..4 {
                        row.col(|_| {});
                    }
                    if row.response().clicked() {
                        toggle = Some(item.key.clone());
                    }
                    return;
                }
                let Some(package) = &item.package else {
                    return;
                };
                row.col(|ui| {
                    let response = ui.add(
                        egui::Label::new(&package.name)
                            .truncate()
                            .sense(egui::Sense::click()),
                    );
                    if item.advisories > 0 && response.clicked() {
                        open = Some(package.name.clone());
                    }
                    response.on_hover_text(format!(
                        "{} @ {}\n{} · {}\n{} advisories in this report",
                        package.name,
                        package.version,
                        package.ecosystem,
                        package.source,
                        item.advisories
                    ));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&package.version).truncate());
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&package.ecosystem).truncate());
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&package.source).truncate());
                });
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if item.advisories == 0 {
                            ui.label(egui::RichText::new("—").color(theme::muted(ui)));
                        } else {
                            ui.label(
                                egui::RichText::new(item.advisories.to_string())
                                    .color(theme::tone(ui, theme::Tone::Warn)),
                            );
                        }
                    });
                });
            });
        });
    if let Some(key) = toggle
        && !state.collapsed.remove(&key)
    {
        state.collapsed.insert(key);
    }
    open
}

fn toolbar(ui: &mut egui::Ui, report: &Report, state: &mut State) {
    widgets::toolbar(ui, |ui| {
        let width = (ui.available_width() - 250.0).clamp(140.0, 360.0);
        widgets::search_field(ui, &mut state.search, "Search installed packages", width);
        egui::ComboBox::from_id_salt("installed-package-grouping")
            .selected_text(match state.grouping {
                Grouping::Ecosystem => "By ecosystem",
                Grouping::Source => "By source",
                Grouping::Flat => "Flat list",
            })
            .width(126.0)
            .show_ui(ui, |ui| {
                for (value, label) in [
                    (Grouping::Ecosystem, "By ecosystem"),
                    (Grouping::Source, "By source"),
                    (Grouping::Flat, "Flat list"),
                ] {
                    ui.selectable_value(&mut state.grouping, value, label);
                }
            });
        if widgets::button(ui, "Clear", !state.search.trim().is_empty()).clicked() {
            state.search.clear();
        }
        widgets::caption(ui, format!("{} packages", report.packages.len()));
    });
}

fn empty(ui: &mut egui::Ui, report: &Report, state: &mut State) {
    widgets::card(ui, |ui| {
        if report.packages.is_empty() {
            ui.strong("No supported installed packages found");
            widgets::caption(
                ui,
                "SweepLoom reads global Cargo, npm, pip, Composer and RubyGems metadata, plus supported Linux system package databases. It does not walk the disk to guess at installations.",
            );
        } else {
            ui.strong("No packages match this search");
            if widgets::button(ui, "Clear search", true).clicked() {
                state.search.clear();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweeploom_osv::Hit;

    fn package(name: &str, ecosystem: &str) -> Package {
        Package {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            ecosystem: ecosystem.to_owned(),
            source: if ecosystem == "npm" { "npm" } else { "pip" }.to_owned(),
        }
    }

    #[test]
    fn packages_without_advisories_survive_grouping_search_and_advisory_filters() {
        let mut report = Report {
            packages: vec![package("left-pad", "npm"), package("requests", "PyPI")],
            checked: 2,
            hits: vec![Hit {
                package: "left-pad".to_owned(),
                version: "1.0.0".to_owned(),
                ecosystem: "npm".to_owned(),
                id: "GHSA-1".to_owned(),
                ..Hit::default()
            }],
            notes: Vec::new(),
            partial: false,
        };
        let mut state = State::default();
        let listed = rows(&report, &state);
        assert_eq!(listed.iter().filter(|row| row.package.is_some()).count(), 2);
        assert!(listed.iter().any(|row| {
            row.package
                .as_ref()
                .is_some_and(|pkg| pkg.name == "requests")
        }));

        state.search = "requests".to_owned();
        let searched = rows(&report, &state);
        assert_eq!(
            searched.iter().filter(|row| row.package.is_some()).count(),
            1
        );
        assert_eq!(searched[1].package.as_ref().unwrap().name, "requests");

        report.hits.clear();
        state.search.clear();
        assert_eq!(
            rows(&report, &state)
                .iter()
                .filter(|row| row.package.is_some())
                .count(),
            2
        );
    }
}
