//! GPU › NPU: the neural processing unit of the machine. Load, memory, driver and status, a live
//! chart of the last 60 readings (the NPU is not recorded in history), its problems and the
//! processes that use it. A row opens the Inspector over the modal.

use eframe::egui::{self, Align, Layout, RichText};
use sweeploom_hostperf::{GpuAdapter, GpuNow};

use super::gpu_apps::names;
use super::gpu_devices::{self, Device};
use super::gpu_issues::{self, IssueLine};
use super::kit::{self, GAP, Kpi, kpi};
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::inspect::{InspectTab, Subject};
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::series::{Line, Style, TimeChart, Unit, time_chart};

const COLS: &[Col] = &[("Load", 64.0), ("Memory", 90.0)];
/// Height of one problem line.
const LINE_H: f32 = 18.0;
/// The chart with its title row is never shorter, never taller than this.
const CHART_MIN: f32 = 68.0;
const CHART_MAX: f32 = 240.0;

fn kpi_row(ui: &mut egui::Ui, npu: &GpuAdapter, lines: &[IssueLine]) {
    let mem = npu.memory();
    let status = lines.first();
    let load = Kpi {
        tone: if npu.total_pct >= 90.0 {
            Tone::Caution
        } else {
            Tone::Neutral
        },
        ..kpi(
            "Load",
            format!("{:.0} %", npu.total_pct),
            "neural engine".into(),
            "How busy the NPU is: the busiest engine type, each summed over processes.",
        )
    };
    let status_kpi = Kpi {
        tone: gpu_issues::worst(lines).unwrap_or(Tone::Ok),
        ..kpi(
            "Status",
            status.map_or("OK".to_owned(), |l| l.short.clone()),
            status.map_or("no problems found".to_owned(), |l| l.text.clone()),
            "Problems Windows reports for the NPU, or found from its memory and load.",
        )
    };
    kit::kpis(
        ui,
        &[
            load,
            kpi(
                "Memory",
                format_bytes(mem.used.unwrap_or(0)),
                format!("of {} shared", kit::bytes(mem.total)),
                "System RAM the NPU holds. It has no memory of its own.",
            ),
            kpi(
                "Driver",
                npu.driver
                    .version
                    .clone()
                    .unwrap_or_else(|| "\u{2014}".into()),
                gpu_devices::driver_text(&npu.driver),
                "Driver version, month and provider.",
            ),
            status_kpi,
        ],
    );
}

fn issue_lines(ui: &mut egui::Ui, lines: &[IssueLine]) {
    for l in lines {
        ui.add_sized(
            [ui.available_width(), LINE_H],
            egui::Label::new(
                RichText::new(&l.text)
                    .size(12.5)
                    .color(theme::tone(ui, l.tone)),
            )
            .truncate(),
        );
    }
    if !lines.is_empty() {
        ui.add_space(GAP);
    }
}

/// The last 60 readings of the NPU load, one a second while the modal is open.
fn live_chart(app: &SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let end = f64::from(
        app.vitals
            .rings
            .fast
            .iter()
            .next_back()
            .map_or_else(kit::now_s, |p| p.at),
    );
    let points: Vec<(f64, Option<f32>)> = app.vitals.npu_line().map_or_else(Vec::new, |line| {
        let first = end - line.len().saturating_sub(1) as f64;
        line.iter()
            .enumerate()
            .map(|(i, v)| (first + i as f64, Some(*v)))
            .collect()
    });
    widgets::row(ui, kit::TITLE_H, |ui| {
        ui.label(RichText::new("NPU, last 60 readings").size(13.5).strong());
        widgets::info_mark(
            ui,
            "The NPU is not recorded in history, so only the last minute is shown.",
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            widgets::caption(ui, "NPU history is not recorded");
        });
    });
    let lines = [Line {
        label: "NPU",
        color: theme::series(ui, 0),
        style: Style::Line,
        points: &points,
    }];
    let chart = TimeChart {
        lines: &lines,
        t0: end - 59.0,
        t1: end,
        step_s: 2.0,
        y_max: Some(100.0),
        unit: Unit::Percent,
        thresholds: &[],
        marks: &[],
        ribbon: None,
    };
    let size = egui::vec2(ui.available_width(), (height - kit::TITLE_H).max(40.0));
    let _ = time_chart(ui, ui.id().with("npu-live"), &chart, size);
}

fn rows(app: &SweepLoomApp, npu: &GpuAdapter) -> Vec<AppRow> {
    let keys = names(app);
    npu.procs
        .iter()
        .map(|p| {
            let known = keys.get(&p.pid);
            let mem = p.dedicated.unwrap_or(0) + p.shared.unwrap_or(0);
            let engines: Vec<String> = p
                .engines
                .iter()
                .map(|e| format!("{} {:.1} %", e.kind, e.pct))
                .collect();
            AppRow {
                subject: known.map(|(k, _)| Subject::Process(*k)),
                title: known.map_or_else(|| format!("PID {}", p.pid), |(_, n)| n.clone()),
                cells: vec![format!("{:.1} %", p.total_pct), format_bytes(mem)],
                tone: Tone::Neutral,
                spark: Vec::new(),
                hover: engines.join("\n"),
            }
        })
        .collect()
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui, g: &GpuNow) {
    let Some(npu) = &g.npu else {
        kit::empty(ui, "No NPU reading yet.");
        return;
    };
    let lines = gpu_devices::issues_of(
        app,
        &Device {
            a: npu,
            offline: false,
        },
    );
    kpi_row(ui, npu, &lines);
    ui.add_space(GAP);
    issue_lines(ui, &lines);
    let rows = rows(app, npu);
    // The table needs its header and the rows it has (up to five); the chart takes the rest.
    let table = widgets::fit::TABLE_HEAD + widgets::TABLE_ROW * rows.len().clamp(1, 5) as f32;
    let left = ui.available_height() - GAP - table;
    live_chart(app, ui, left.clamp(CHART_MIN, CHART_MAX));
    ui.add_space(GAP);
    if rows.is_empty() {
        kit::empty(ui, "No process is using the NPU right now.");
        return;
    }
    app_table(
        app,
        ui,
        "vitals-npu-apps",
        COLS,
        &rows,
        InspectTab::Overview,
    );
}
