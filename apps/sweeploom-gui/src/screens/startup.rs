//! Programs and tasks that start automatically, joined to current processes.

use std::time::Duration;

use eframe::egui;
use egui_extras::{Column, TableRow};
use sweeploom_inventory::StartupReport;

use super::inventory_view as view;
use super::startup_rows::{self, StartupGroup, StartupLine, StartupRow};
use crate::app::SweepLoomApp;
use crate::inventory::InventoryCache;
use crate::sort::{Col, Sort, header_cell};

pub(crate) struct StartupUi {
    pub(crate) report: InventoryCache<StartupReport>,
    pub(crate) search: String,
    pub(crate) group: StartupGroup,
    pub(crate) sort: Sort,
    pub(crate) selected: Option<String>,
    pub(crate) detail_tab: view::DetailTab,
}

impl Default for StartupUi {
    fn default() -> Self {
        Self {
            report: InventoryCache::default(),
            search: String::new(),
            group: StartupGroup::Source,
            sort: Sort {
                col: Col::Name,
                desc: false,
            },
            selected: None,
            detail_tab: view::DetailTab::Overview,
        }
    }
}

pub fn ui_startup(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    app.startup.report.want(
        ui.ctx(),
        Duration::from_secs(30),
        sweeploom_inventory::startup_inventory,
    );
    let Some(report) = app.startup.report.latest().cloned() else {
        crate::widgets::toolbar(ui, |ui| {
            crate::widgets::search_field(
                ui,
                &mut app.startup.search,
                "Search startup items",
                220.0,
            );
        });
        view::loading(ui, "Reading registry, startup folders and scheduled tasks…");
        return;
    };
    let processes = app
        .snapshot
        .as_ref()
        .map_or(&[][..], |snapshot| snapshot.processes.as_slice());
    let rows = startup_rows::collect(&report.entries, processes);
    let enabled = rows.iter().filter(|row| row.entry.enabled).count();
    let running = rows.iter().filter(|row| row.process.is_some()).count();
    let disabled = rows.len() - enabled;
    view::summary(
        ui,
        &[
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::Overview),
                label: "Startup entries".to_owned(),
                value: rows.len().to_string(),
                sub: "Registry, folders and tasks".to_owned(),
                tone: crate::theme::Tone::Neutral,
                viz: crate::widgets::TileViz::None,
            },
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::History),
                label: "Enabled".to_owned(),
                value: enabled.to_string(),
                sub: "Allowed to start automatically".to_owned(),
                tone: crate::theme::Tone::Info,
                viz: crate::widgets::TileViz::None,
            },
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::Cpu),
                label: "Running now".to_owned(),
                value: running.to_string(),
                sub: "Matched to a live process".to_owned(),
                tone: crate::theme::Tone::Ok,
                viz: crate::widgets::TileViz::None,
            },
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::Settings),
                label: "Disabled".to_owned(),
                value: disabled.to_string(),
                sub: "Kept visible for review".to_owned(),
                tone: crate::theme::Tone::Muted,
                viz: crate::widgets::TileViz::None,
            },
        ],
    );
    crate::widgets::toolbar(ui, |ui| {
        crate::widgets::search_field(ui, &mut app.startup.search, "Search startup items", 220.0);
        crate::widgets::segmented(
            ui,
            &mut app.startup.group,
            &[
                (StartupGroup::Source, "Group: Source"),
                (StartupGroup::Scope, "Group: Scope"),
            ],
        );
        if crate::widgets::pointer(ui.button("Refresh"))
            .on_hover_text("Read startup sources again in the background")
            .clicked()
        {
            app.startup.report.refresh();
        }
    });
    let filtered: Vec<_> = rows
        .into_iter()
        .filter(|row| {
            let command = row.command.as_str();
            let source = row.entry.source.label();
            let scope = row.entry.scope.label();
            view::matches(
                &app.startup.search,
                &[row.entry.name.as_str(), command, source, scope],
            )
        })
        .collect();
    let filtered_running = filtered.iter().filter(|row| row.process.is_some()).count();
    crate::widgets::caption(
        ui,
        format!(
            "{} of {} shown · {} running · select a row for details",
            filtered.len(),
            report.entries.len(),
            filtered_running
        ),
    );
    view::issues(ui, &report.issues);
    ui.add_space(crate::theme::SM);
    if filtered.is_empty() {
        view::empty(ui, "No startup items match this search.");
        return;
    }
    let lines = startup_rows::lines(&filtered, app.startup.group, app.startup.sort);
    let mut sort = app.startup.sort;
    let mut selected = app.startup.selected.clone();
    table(ui, &lines, &mut sort, &mut selected, app.sample_period);
    app.startup.sort = sort;
    if selected != app.startup.selected {
        app.startup.detail_tab = view::DetailTab::Overview;
    }
    app.startup.selected = selected;
    super::startup_detail::draw(app, ui, &filtered);
}

fn table(
    ui: &mut egui::Ui,
    lines: &[StartupLine],
    sort: &mut Sort,
    selected: &mut Option<String>,
    period: Option<Duration>,
) {
    let wide = ui.available_width() >= 880.0;
    crate::widgets::fit::trailing(ui, 0.0, |ui, height| {
        let mut table = crate::widgets::table(ui, "startup-inventory")
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .min_scrolled_height(height)
            .max_scroll_height(height)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().at_least(190.0).clip(true))
            .column(Column::initial(126.0).at_least(86.0).clip(true))
            .column(Column::exact(88.0).clip(true))
            .column(Column::exact(64.0).clip(true))
            .column(Column::exact(82.0).clip(true));
        if wide {
            table = table.column(Column::exact(96.0).clip(true));
        }
        table
            .header(30.0, |mut header| {
                header.col(|ui| header_cell(ui, sort, Col::Name, "Startup item"));
                header.col(|ui| {
                    ui.strong("Source / scope");
                });
                header.col(|ui| header_cell(ui, sort, Col::Status, "State"));
                header.col(|ui| header_cell(ui, sort, Col::Cpu, "CPU"));
                header.col(|ui| header_cell(ui, sort, Col::Size, "Memory"));
                if wide {
                    header.col(|ui| {
                        ui.strong("Disk /s");
                    });
                }
            })
            .body(|body| {
                body.rows(52.0, lines.len(), |mut row| match lines.get(row.index()) {
                    Some(StartupLine::Group { title, count }) => {
                        group_row(&mut row, title, *count, wide)
                    }
                    Some(StartupLine::Row(item)) => {
                        fill_row(&mut row, item, wide, selected, period)
                    }
                    None => {}
                });
            });
    });
}

fn group_row(row: &mut TableRow<'_, '_>, title: &str, count: usize, wide: bool) {
    row.col(|ui| view::group_header(ui, title, count));
    for _ in 0..if wide { 5 } else { 4 } {
        row.col(|_| {});
    }
}

fn fill_row(
    row: &mut TableRow<'_, '_>,
    item: &StartupRow,
    wide: bool,
    selected: &mut Option<String>,
    period: Option<Duration>,
) {
    row.set_selected(selected.as_deref() == Some(item.entry.id.as_str()));
    row.col(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let title = startup_rows::display_name(&item.entry);
            ui.add(
                egui::Label::new(egui::RichText::new(title).strong())
                    .truncate()
                    .selectable(false),
            )
            .on_hover_text(&item.entry.name);
            let subtitle = item.entry.description.as_ref().map_or_else(
                || {
                    item.executable
                        .as_ref()
                        .and_then(|path| path.file_name())
                        .map_or_else(
                            || item.entry.source.label().to_owned(),
                            |name| name.to_string_lossy().into_owned(),
                        )
                },
                Clone::clone,
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(subtitle)
                        .small()
                        .color(crate::theme::muted(ui)),
                )
                .truncate()
                .selectable(false),
            );
        });
    });
    row.col(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(item.entry.source.label());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(item.entry.scope.label())
                        .small()
                        .color(crate::theme::muted(ui)),
                )
                .selectable(false),
            );
        });
    });
    row.col(|ui| {
        let state = if !item.entry.enabled {
            "Disabled"
        } else if item.process.is_some() {
            "Running"
        } else {
            "Not running"
        };
        crate::widgets::status_pill(ui, state);
    });
    row.col(|ui| view::cpu(ui, item.process.as_ref(), false));
    row.col(|ui| view::memory(ui, item.process.as_ref(), false));
    if wide {
        row.col(|ui| view::disk(ui, item.process.as_ref(), period, false));
    }
    if view::finish(row.response())
        .on_hover_text("Open startup item details")
        .clicked()
    {
        *selected = Some(item.entry.id.clone());
    }
}
