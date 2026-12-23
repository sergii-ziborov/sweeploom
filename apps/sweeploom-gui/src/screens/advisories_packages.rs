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
    selected: Option<SelectedPackage>,
}

#[derive(Clone, Debug)]
struct SelectedPackage {
    package: Package,
    advisories: usize,
}

#[cfg(debug_assertions)]
impl State {
    pub(super) fn select_for_shot(&mut self, report: &Report, name: &str) {
        self.selected = rows(report, self).into_iter().find_map(|row| {
            (row.package
                .as_ref()
                .is_some_and(|package| package.name == name))
            .then(|| SelectedPackage {
                package: row.package.expect("matched package row"),
                advisories: row.advisories,
            })
        });
    }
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
    let mut seen = HashSet::new();
    for package in &report.packages {
        let identity = (
            package.ecosystem.clone(),
            package.name.clone(),
            package.version.clone(),
            package.source.clone(),
        );
        if !seen.insert(identity) || (!query.is_empty() && !matches(package, &query)) {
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
                    "installed:{}:{}:{}:{}",
                    package.ecosystem, package.name, package.version, package.source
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
    let mut select = None;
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
                    ui.add(egui::Label::new(&package.name).truncate())
                        .on_hover_text(format!(
                            "{} @ {}\n{} · {}\n{} advisories in this report\nClick anywhere in the row for details",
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
                let response = widgets::pointer(row.response());
                if response.clicked() {
                    select = Some(SelectedPackage {
                        package: package.clone(),
                        advisories: item.advisories,
                    });
                }
                #[cfg(test)]
                response.ctx.data_mut(|data| {
                    data.insert_temp(
                        egui::Id::new(("test-installed-package", &package.name)),
                        response.rect,
                    );
                });
            });
        });
    if let Some(key) = toggle
        && !state.collapsed.remove(&key)
    {
        state.collapsed.insert(key);
    }
    if let Some(selected) = select {
        state.selected = Some(selected);
    }
    details(ui.ctx(), &mut state.selected)
}

fn details(ctx: &egui::Context, selected: &mut Option<SelectedPackage>) -> Option<String> {
    let selected_package = selected.clone()?;
    let package = &selected_package.package;
    let size =
        super::detail::detail_content_size(super::detail::detail_size(ctx.content_rect().size()));
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut open = None;
    egui::Modal::new(egui::Id::new("osv-installed-package-detail"))
        .frame(egui::Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui)
                .inner_margin(egui::Margin::same(theme::LG as i8))
                .show(ui, |ui| {
                    ui.set_width(size.x.min(520.0 - 2.0 * theme::LG));
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.heading(&package.name);
                            widgets::caption(ui, "Installed package");
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.separator();
                    egui::Grid::new("installed-package-detail-fields")
                        .num_columns(2)
                        .spacing([theme::LG, theme::SM])
                        .show(ui, |ui| {
                            ui.strong("Version");
                            ui.label(&package.version);
                            ui.end_row();
                            ui.strong("Ecosystem");
                            ui.label(&package.ecosystem);
                            ui.end_row();
                            ui.strong("Source");
                            ui.label(&package.source);
                            ui.end_row();
                            ui.strong("Advisories");
                            ui.label(selected_package.advisories.to_string());
                            ui.end_row();
                        });
                    ui.add_space(theme::MD);
                    if selected_package.advisories == 0 {
                        widgets::caption(ui, "No advisories found in this report.");
                    } else {
                        let response = widgets::button(
                            ui,
                            &format!("View advisories ({})", selected_package.advisories),
                            true,
                        );
                        #[cfg(test)]
                        response.ctx.data_mut(|data| {
                            data.insert_temp(
                                egui::Id::new("test-package-view-advisories"),
                                response.rect,
                            );
                        });
                        if response.clicked() {
                            open = Some(package.name.clone());
                            close = true;
                        }
                    }
                });
        });
    if close {
        *selected = None;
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
        let total = report
            .packages
            .iter()
            .map(|package| {
                (
                    package.ecosystem.as_str(),
                    package.name.as_str(),
                    package.version.as_str(),
                    package.source.as_str(),
                )
            })
            .collect::<HashSet<_>>()
            .len();
        widgets::caption(ui, format!("{total} packages"));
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
    fn identical_inventory_rows_are_deduplicated_without_merging_real_variants() {
        let original = package("left-pad", "npm");
        let mut other_version = original.clone();
        other_version.version = "2.0.0".to_owned();
        let mut other_source = original.clone();
        other_source.source = "global npm".to_owned();
        let report = Report {
            packages: vec![original.clone(), original, other_version, other_source],
            checked: 4,
            hits: Vec::new(),
            notes: Vec::new(),
            partial: false,
        };
        let listed = rows(&report, &State::default());
        let packages: Vec<_> = listed
            .iter()
            .filter_map(|row| row.package.as_ref())
            .collect();
        assert_eq!(packages.len(), 3);
        assert!(listed.iter().any(|row| {
            row.group
                .as_ref()
                .is_some_and(|(label, count)| label == "npm" && *count == 3)
        }));
        let keys: HashSet<_> = listed.iter().map(|row| &row.key).collect();
        assert_eq!(keys.len(), listed.len(), "row IDs must stay unique");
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

    fn draw(
        ctx: &egui::Context,
        report: &Report,
        state: &mut State,
        events: Vec<egui::Event>,
    ) -> Option<String> {
        let mut open = None;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                open = show(ui, report, state);
            });
        });
        open
    }

    fn click(
        ctx: &egui::Context,
        report: &Report,
        state: &mut State,
        at: egui::Pos2,
    ) -> Option<String> {
        draw(ctx, report, state, vec![egui::Event::PointerMoved(at)]);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(ctx, report, state, vec![button(true), button(false)])
    }

    fn row_at(ctx: &egui::Context, name: &str) -> egui::Pos2 {
        ctx.data(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new(("test-installed-package", name)))
        })
        .expect("package row was drawn")
        .center()
    }

    #[test]
    fn clicking_anywhere_in_a_package_row_without_advisories_opens_details() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
        let report = Report {
            packages: vec![package("requests", "PyPI")],
            checked: 1,
            hits: Vec::new(),
            notes: Vec::new(),
            partial: false,
        };
        let mut state = State::default();
        draw(&ctx, &report, &mut state, Vec::new());
        draw(&ctx, &report, &mut state, Vec::new());
        let open = click(&ctx, &report, &mut state, row_at(&ctx, "requests"));
        assert_eq!(open, None, "details must not switch to the advisory list");
        let selected = state.selected.expect("the whole row opens package details");
        assert_eq!(selected.package.name, "requests");
        assert_eq!(selected.advisories, 0);
    }

    #[test]
    fn package_details_open_the_matching_advisories_on_demand() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::prefs::ThemeMode::Dark, 1.0);
        let report = Report {
            packages: vec![package("left-pad", "npm")],
            checked: 1,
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
        draw(&ctx, &report, &mut state, Vec::new());
        draw(&ctx, &report, &mut state, Vec::new());
        assert_eq!(
            click(&ctx, &report, &mut state, row_at(&ctx, "left-pad")),
            None,
            "the first click opens details, not a different results view"
        );
        assert!(state.selected.is_some());
        draw(&ctx, &report, &mut state, Vec::new());
        let button = ctx
            .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-package-view-advisories")))
            .expect("advisories button was drawn")
            .center();
        let open = click(&ctx, &report, &mut state, button);
        assert_eq!(open.as_deref(), Some("left-pad"));
        assert!(state.selected.is_none());
    }
}
