//! Local services, including stopped entries and shared host-process resources.

use std::time::Duration;

use eframe::egui;
use egui_extras::{Column, TableRow};
use sweeploom_core::ProcessSnapshot;
use sweeploom_inventory::{ServiceReport, ServiceStatus, StartType};

use super::inventory_view as view;
use super::services_rows::{self, ServiceGroup, ServiceLine, ServiceRow};
use crate::app::SweepLoomApp;
use crate::inventory::InventoryCache;
use crate::sort::{Col, Sort, header_cell};

pub(crate) struct ServicesUi {
    pub(crate) report: InventoryCache<ServiceReport>,
    pub(crate) search: String,
    pub(crate) group: ServiceGroup,
    pub(crate) sort: Sort,
    pub(crate) selected: Option<String>,
    pub(crate) detail_tab: view::DetailTab,
}

impl Default for ServicesUi {
    fn default() -> Self {
        Self {
            report: InventoryCache::default(),
            search: String::new(),
            group: ServiceGroup::Status,
            sort: Sort {
                col: Col::Name,
                desc: false,
            },
            selected: None,
            detail_tab: view::DetailTab::Overview,
        }
    }
}

pub fn ui_services(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    app.services.report.want(
        ui.ctx(),
        Duration::from_secs(10),
        sweeploom_inventory::service_inventory,
    );
    let Some(report) = app.services.report.latest().cloned() else {
        crate::widgets::toolbar(ui, |ui| {
            crate::widgets::search_field(ui, &mut app.services.search, "Search services", 220.0);
        });
        view::loading(
            ui,
            "Reading active and stopped services from the Service Control Manager…",
        );
        return;
    };
    let processes = app
        .snapshot
        .as_ref()
        .map_or(&[][..], |snapshot| snapshot.processes.as_slice());
    let rows = services_rows::collect(&report.services, processes);
    let running = rows
        .iter()
        .filter(|row| row.service.status == ServiceStatus::Running)
        .count();
    let stopped = rows
        .iter()
        .filter(|row| row.service.status == ServiceStatus::Stopped)
        .count();
    let automatic = rows
        .iter()
        .filter(|row| row.service.start_type == StartType::Automatic)
        .count();
    view::summary(
        ui,
        &[
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::Overview),
                label: "Services".to_owned(),
                value: rows.len().to_string(),
                sub: "Registered on this PC".to_owned(),
                tone: crate::theme::Tone::Neutral,
                viz: crate::widgets::TileViz::None,
            },
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::Cpu),
                label: "Running".to_owned(),
                value: running.to_string(),
                sub: "Active in the latest read".to_owned(),
                tone: crate::theme::Tone::Ok,
                viz: crate::widgets::TileViz::None,
            },
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::History),
                label: "Stopped".to_owned(),
                value: stopped.to_string(),
                sub: "Not currently running".to_owned(),
                tone: crate::theme::Tone::Muted,
                viz: crate::widgets::TileViz::None,
            },
            crate::widgets::StatTile {
                icon: Some(crate::icons::Glyph::Settings),
                label: "Automatic start".to_owned(),
                value: automatic.to_string(),
                sub: "Configured to start with Windows".to_owned(),
                tone: crate::theme::Tone::Info,
                viz: crate::widgets::TileViz::None,
            },
        ],
    );
    crate::widgets::toolbar(ui, |ui| {
        crate::widgets::search_field(ui, &mut app.services.search, "Search services", 220.0);
        crate::widgets::segmented(
            ui,
            &mut app.services.group,
            &[
                (ServiceGroup::Status, "Group: Status"),
                (ServiceGroup::Host, "Group: Host"),
            ],
        );
        if crate::widgets::pointer(ui.button("Refresh"))
            .on_hover_text("Read service state and metadata again in the background")
            .clicked()
        {
            app.services.report.refresh();
        }
    });
    let filtered: Vec<_> = rows
        .into_iter()
        .filter(|row| {
            let pid = row.service.pid.to_string();
            view::matches(
                &app.services.search,
                &[
                    row.service.name.as_str(),
                    row.service.display_name.as_str(),
                    row.service.status.label(),
                    row.service.start_type.label(),
                    row.service.account.as_str(),
                    row.command.as_str(),
                    pid.as_str(),
                ],
            )
        })
        .collect();
    let filtered_running = filtered
        .iter()
        .filter(|row| row.service.status == ServiceStatus::Running)
        .count();
    crate::widgets::caption(
        ui,
        format!(
            "{} of {} shown · {} running · shared-host metrics are marked in details",
            filtered.len(),
            report.services.len(),
            filtered_running
        ),
    );
    view::issues(ui, &report.issues);
    ui.add_space(crate::theme::SM);
    if filtered.is_empty() {
        view::empty(ui, "No services match this search.");
        return;
    }
    let lines = services_rows::lines(&filtered, app.services.group, app.services.sort);
    let mut sort = app.services.sort;
    let mut selected = app.services.selected.clone();
    table(ui, &lines, &mut sort, &mut selected, app.sample_period);
    app.services.sort = sort;
    if selected != app.services.selected {
        app.services.detail_tab = view::DetailTab::Overview;
    }
    app.services.selected = selected;
    super::service_detail::draw(app, ui, &filtered);
}

fn table(
    ui: &mut egui::Ui,
    lines: &[ServiceLine],
    sort: &mut Sort,
    selected: &mut Option<String>,
    period: Option<Duration>,
) {
    let wide = ui.available_width() >= 880.0;
    crate::widgets::fit::trailing(ui, 0.0, |ui, height| {
        let mut table = crate::widgets::table(ui, "service-inventory")
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .min_scrolled_height(height)
            .max_scroll_height(height)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().at_least(190.0).clip(true))
            .column(Column::initial(100.0).at_least(82.0).clip(true))
            .column(Column::exact(116.0).clip(true))
            .column(Column::exact(64.0).clip(true))
            .column(Column::exact(82.0).clip(true));
        if wide {
            table = table.column(Column::exact(96.0).clip(true));
        }
        table
            .header(30.0, |mut header| {
                header.col(|ui| header_cell(ui, sort, Col::Name, "Service"));
                header.col(|ui| header_cell(ui, sort, Col::Status, "State"));
                header.col(|ui| header_cell(ui, sort, Col::Pid, "Start / PID"));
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
                    Some(ServiceLine::Group {
                        title,
                        host,
                        count,
                        running,
                    }) => group_row(
                        &mut row,
                        title,
                        host.as_deref(),
                        *count,
                        *running,
                        wide,
                        period,
                    ),
                    Some(ServiceLine::Row(item)) => {
                        fill_row(&mut row, item, wide, selected, period)
                    }
                    None => {}
                });
            });
    });
}

fn group_row(
    row: &mut TableRow<'_, '_>,
    title: &str,
    host: Option<&ProcessSnapshot>,
    count: usize,
    running: usize,
    wide: bool,
    period: Option<Duration>,
) {
    row.col(|ui| view::group_header(ui, title, count, Some(running)));
    row.col(|ui| {
        if host.is_some() {
            ui.label("Host total");
        }
    });
    row.col(|_| {});
    row.col(|ui| view::cpu(ui, host, host.is_some()));
    row.col(|ui| view::memory(ui, host, host.is_some()));
    if wide {
        row.col(|ui| view::disk(ui, host, period, host.is_some()));
    }
}

fn fill_row(
    row: &mut TableRow<'_, '_>,
    item: &ServiceRow,
    wide: bool,
    selected: &mut Option<String>,
    period: Option<Duration>,
) {
    row.set_selected(selected.as_deref() == Some(item.service.name.as_str()));
    row.col(|ui| {
        view::primary_cell(
            ui,
            crate::icons::Glyph::Sessions,
            &item.service.display_name,
            &item.service.name,
            &item.service.description,
        );
    });
    row.col(|ui| {
        let tone = match item.service.status {
            ServiceStatus::Running => crate::theme::Tone::Ok,
            ServiceStatus::Paused | ServiceStatus::StartPending | ServiceStatus::StopPending => {
                crate::theme::Tone::Caution
            }
            ServiceStatus::Stopped | ServiceStatus::Other(_) => crate::theme::Tone::Muted,
        };
        view::state(ui, item.service.status.label(), tone);
    });
    row.col(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(item.service.start_type.label());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(if item.service.pid == 0 {
                        "—".to_owned()
                    } else {
                        format!("PID {}", item.service.pid)
                    })
                    .small()
                    .color(crate::theme::muted(ui)),
                )
                .selectable(false),
            );
        });
    });
    row.col(|ui| view::cpu(ui, item.host.as_ref(), item.shared_host));
    row.col(|ui| view::memory(ui, item.host.as_ref(), item.shared_host));
    if wide {
        row.col(|ui| view::disk(ui, item.host.as_ref(), period, item.shared_host));
    }
    if view::finish(row.response())
        .on_hover_text("Open service details")
        .clicked()
    {
        *selected = Some(item.service.name.clone());
    }
}
