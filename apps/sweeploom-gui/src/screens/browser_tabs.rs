//! Open browser pages and the separate task-manager process table.

use sweeploom_browser::process_caption;
use sweeploom_core::{BrowserPart, ProcessKey, ProcessSnapshot, browser_identity};
use sweeploom_tabs::Titles;

#[cfg(test)]
use super::browser_pages::{companion_tab, public_companion_tabs, title_request};
use super::browser_state::BrowserTabsView;
use crate::format::{cpu_percent_label, format_bytes};
use crate::sort::{Col, Sort, header_cell};
use crate::widgets::table_scroll_height;
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

#[cfg(test)]
#[path = "browser_tabs_tests.rs"]
mod tests;

struct TaskRow {
    key: ProcessKey,
    family: &'static str,
    role: String,
    page: String,
    linked: bool,
    pid: u32,
    rss: u64,
    cpu: f32,
    remote: String,
}

pub fn draw(app: &mut crate::app::SweepLoomApp, ui: &mut egui::Ui) {
    let process_count = app.snapshot.as_ref().map_or(0, |snapshot| {
        snapshot
            .processes
            .iter()
            .filter(|process| browser_identity(process).is_some())
            .count()
    });
    let page_count = app
        .browser
        .titles
        .latest()
        .map_or(0, |titles| titles.tabs.len());
    let mut view = app.browser.tab_view;
    ui.horizontal(|ui| {
        ui.selectable_value(
            &mut view,
            BrowserTabsView::OpenTabs,
            if page_count > 0 {
                format!("Open tabs · {page_count}")
            } else {
                "Open tabs".to_owned()
            },
        );
        ui.selectable_value(
            &mut view,
            BrowserTabsView::Processes,
            format!("Processes · {process_count}"),
        );
    });
    app.browser.tab_view = view;
    ui.add_space(crate::theme::SM);
    match view {
        BrowserTabsView::OpenTabs => super::browser_pages::draw(app, ui),
        BrowserTabsView::Processes => draw_processes(app, ui),
    }
}

fn draw_processes(app: &mut crate::app::SweepLoomApp, ui: &mut egui::Ui) {
    ui.label(
        RichText::new(
            "Select a row for process details. Window titles belong only to their main browser process; no renderer-to-tab attribution is guessed.",
        )
        .color(crate::theme::muted(ui)),
    );
    let Some(rows) = app
        .snapshot
        .as_ref()
        .map(|snapshot| collect(&snapshot.processes, app.browser.titles.latest()))
    else {
        ui.spinner();
        ui.label("Waiting for the first process sample…");
        return;
    };
    if rows.is_empty() {
        ui.label("No browser processes in the latest sample.");
        return;
    }
    let mut rows = rows;
    let mut sort = app.browser.tab_sort;
    sort_rows(&mut rows, sort);
    let mut picked = None;
    draw_table(
        ui,
        &rows,
        (&mut sort, app.browser.selected_tab),
        &mut picked,
    );
    app.browser.tab_sort = sort;
    if let Some((key, focus)) = picked {
        app.browser.selected_tab = Some(key);
        app.inspect.open(
            crate::inspect::Subject::Process(key),
            crate::inspect::InspectTab::Overview,
            Some(focus),
        );
    }
}

fn collect(processes: &[ProcessSnapshot], titles: Option<&Titles>) -> Vec<TaskRow> {
    processes
        .iter()
        .filter_map(|process| {
            let identity = browser_identity(process)?;
            let address = crate::inspect::page_url(&process.command);
            let window = (identity.part == BrowserPart::Main)
                .then_some(titles)
                .flatten()
                .and_then(|titles| {
                    titles
                        .windows
                        .iter()
                        .find(|window| window.pid == process.pid && !window.private)
                })
                .map(|window| window.title.clone());
            let page = address.clone().or(window);
            Some(TaskRow {
                key: process.key,
                family: identity.family,
                role: process_caption(&process.command),
                linked: address.is_some(),
                page: page.unwrap_or_else(|| "No address exposed".to_owned()),
                pid: process.pid,
                rss: process.rss_bytes,
                cpu: process.cpu_percent,
                remote: if process.network.connections_available {
                    remotes(&process.network.remotes)
                } else {
                    "…".to_owned()
                },
            })
        })
        .collect()
}

fn remotes(values: &[String]) -> String {
    join_limited(values.iter().cloned())
}

fn join_limited(mut values: impl Iterator<Item = String>) -> String {
    let mut shown = Vec::new();
    for value in values.by_ref().take(3) {
        shown.push(value);
    }
    let extra = values.count();
    if shown.is_empty() {
        return "—".to_owned();
    }
    if extra > 0 {
        shown.push(format!("+{extra}"));
    }
    shown.join(", ")
}

fn sort_rows(rows: &mut [TaskRow], sort: Sort) {
    rows.sort_by(|left, right| {
        let order = match sort.col {
            Col::Name => left.role.cmp(&right.role),
            Col::Cpu => left.cpu.total_cmp(&right.cpu),
            Col::Status => left.family.cmp(right.family),
            _ => left.rss.cmp(&right.rss),
        };
        if sort.desc { order.reverse() } else { order }
    });
}

fn show_remote_column(width: f32) -> bool {
    width >= 760.0
}

fn draw_table(
    ui: &mut egui::Ui,
    rows: &[TaskRow],
    (sort, highlighted): (&mut Sort, Option<ProcessKey>),
    picked: &mut Option<(ProcessKey, egui::Id)>,
) {
    let height = table_scroll_height(ui).max(140.0);
    let remote = show_remote_column(ui.available_width());
    let (browser, role, address, pid, memory, cpu) = if remote {
        (96.0, 148.0, 160.0, 68.0, 80.0, 64.0)
    } else {
        (80.0, 128.0, 120.0, 60.0, 72.0, 56.0)
    };
    let mut table = TableBuilder::new(ui)
        .id_salt("browser-tasks")
        .sense(egui::Sense::click())
        .max_scroll_height(height)
        .column(Column::exact(browser).clip(true))
        .column(Column::exact(role).clip(true))
        .column(Column::remainder().at_least(address).clip(true))
        .column(Column::exact(pid).clip(true))
        .column(Column::exact(memory).clip(true))
        .column(Column::exact(cpu).clip(true));
    if remote {
        table = table.column(Column::remainder().at_least(120.0).clip(true));
    }
    table
        .header(30.0, |mut header| {
            header.col(|ui| header_cell(ui, sort, Col::Status, "Browser"));
            header.col(|ui| header_cell(ui, sort, Col::Name, "Role"));
            header.col(|ui| {
                ui.horizontal(|ui| ui.strong("Address / window"));
            });
            header.col(|ui| {
                ui.horizontal(|ui| ui.strong("PID"));
            });
            header.col(|ui| header_cell(ui, sort, Col::Size, "Memory"));
            header.col(|ui| header_cell(ui, sort, Col::Cpu, "CPU"));
            if remote {
                header.col(|ui| {
                    ui.horizontal(|ui| ui.strong("Remote"));
                });
            }
        })
        .body(|body| {
            body.rows(crate::widgets::TABLE_ROW, rows.len(), |mut row| {
                let Some(item) = rows.get(row.index()) else {
                    return;
                };
                fill_row(&mut row, item, highlighted, remote, picked);
            });
        });
}

fn fill_row(
    row: &mut egui_extras::TableRow<'_, '_>,
    item: &TaskRow,
    highlighted: Option<ProcessKey>,
    remote: bool,
    picked: &mut Option<(ProcessKey, egui::Id)>,
) {
    row.set_selected(highlighted == Some(item.key));
    row.col(|ui| {
        ui.label(item.family);
    });
    row.col(|ui| {
        ui.add(egui::Label::new(&item.role).truncate());
    });
    row.col(|ui| {
        let color = if item.linked {
            link_color(ui)
        } else {
            crate::theme::muted(ui)
        };
        ui.add(egui::Label::new(RichText::new(&item.page).color(color)).truncate());
    });
    row.col(|ui| {
        ui.label(RichText::new(item.pid.to_string()).color(crate::theme::muted(ui)));
    });
    row.col(|ui| {
        ui.label(format_bytes(item.rss));
    });
    row.col(|ui| {
        let cores = crate::widgets::logical_cores(ui.ctx());
        ui.label(cpu_percent_label(item.cpu, cores))
            .on_hover_text(crate::format::cpu_hover(item.cpu, cores));
    });
    if remote {
        row.col(|ui| {
            ui.add(egui::Label::new(&item.remote).truncate());
        });
    }
    let response = crate::widgets::pointer(row.response());
    if response.clicked() {
        *picked = Some((item.key, response.id));
    }
}

fn link_color(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        crate::theme::accent_soft()
    } else {
        egui::Color32::from_rgb(133, 86, 15)
    }
}
