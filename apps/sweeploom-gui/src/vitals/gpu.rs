//! GPU modal: Overview (the devices, engines now, memory, history) and the tab dispatch. Engines and
//! Apps live in `gpu_apps.rs`, the devices in `gpu_devices.rs`, the NPU tab in `npu.rs`. Windows
//! with GPU counters only.

use eframe::egui;
use sweeploom_hostperf::{GpuNow, MemPool};

use super::gpu_head::picked;
use super::kit::{self, ChartSpec, GAP, Kpi, Series, kpi};
use super::{Range, Tab, gpu_apps, gpu_devices, history, npu};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets;
use crate::widgets::series::{Line, Style, TimeChart, Unit, time_chart};

/// One chart line: time and value.
type Points = Vec<(f64, Option<f32>)>;

pub(super) fn gpu(app: &SweepLoomApp) -> Option<GpuNow> {
    app.vitals.latest().and_then(|n| n.reading.gpu.clone())
}

/// Load of one engine type, summed over adapters.
pub(super) fn engine(g: &GpuNow, kind: &str) -> f32 {
    g.engines
        .iter()
        .filter(|e| e.kind.eq_ignore_ascii_case(kind))
        .map(|e| e.pct)
        .sum::<f32>()
        .min(100.0)
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui, tab: Tab) {
    let Some(g) = gpu(app) else {
        kit::empty(
            ui,
            "GPU counters need two readings; the first numbers appear within two seconds.",
        );
        return;
    };
    match tab {
        Tab::Engines => gpu_apps::engines(app, ui, &g),
        Tab::Apps => gpu_apps::apps(app, ui, &g),
        Tab::Npu => npu::body(app, ui, &g),
        _ => overview(app, ui, &g),
    }
}

/// Memory of the reported adapter: bytes in use and "of 31.5 GB shared".
fn memory_kpi(app: &SweepLoomApp, g: &GpuNow) -> Kpi {
    let (value, sub) = picked(app, g).map_or_else(
        || ("—".to_owned(), "no adapter".to_owned()),
        |a| {
            let mem = a.memory();
            let word = match mem.pool {
                MemPool::Shared => "shared",
                MemPool::Dedicated => "VRAM",
            };
            (
                format_bytes(mem.used.unwrap_or(0)),
                format!("of {} {word}", kit::bytes(mem.total)),
            )
        },
    );
    kpi(
        "Memory",
        value,
        sub,
        "Memory in use on the adapter shown in the header: its own video memory on a card, system RAM on an integrated GPU.",
    )
}

fn kpi_row(app: &SweepLoomApp, ui: &mut egui::Ui, g: &GpuNow) {
    let pct = |v: f32| format!("{v:.0} %");
    let total_kpi = Kpi {
        tone: if g.total_pct >= 90.0 {
            Tone::Warn
        } else {
            Tone::Neutral
        },
        ..kpi(
            "Total",
            pct(g.total_pct),
            "busiest engine".into(),
            "Task Manager's figure: the busiest engine type, each type summed over processes.",
        )
    };
    kit::kpis(
        ui,
        &[
            total_kpi,
            kpi(
                "3D",
                pct(engine(g, "3D")),
                "games, UI, browsers".into(),
                "Rendering: desktop composition, browsers, games, many AI apps.",
            ),
            kpi(
                "Video",
                pct(engine(g, "VideoDecode").max(engine(g, "VideoEncode"))),
                "decode / encode".into(),
                "Hardware video playback and recording.",
            ),
            kpi(
                "Copy",
                pct(engine(g, "Copy")),
                "memory transfers".into(),
                "Moving data between system RAM and the GPU.",
            ),
            memory_kpi(app, g),
        ],
    );
}

/// The Recent range: one line per engine type with any load over the last 60 readings.
fn live_chart(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    // The engine lines hold one value per reading, a second apart while the modal is open.
    let end = f64::from(
        app.vitals
            .rings
            .fast
            .iter()
            .next_back()
            .map_or_else(kit::now_s, |p| p.at),
    );
    let live: Vec<(String, Points)> = app
        .vitals
        .extra
        .engines
        .iter()
        .filter(|(_, v)| v.iter().any(|p| *p > 0.5))
        .map(|(k, v)| {
            let first = end - v.len().saturating_sub(1) as f64;
            let points = v
                .iter()
                .enumerate()
                .map(|(i, p)| (first + i as f64, Some(*p)))
                .collect();
            (k.clone(), points)
        })
        .collect();
    let lines: Vec<Line<'_>> = live
        .iter()
        .enumerate()
        .map(|(i, (k, p))| Line {
            label: k,
            color: theme::series(ui, i),
            style: Style::Line,
            points: p,
        })
        .collect();
    let mut range = app.vitals.view.range;
    widgets::row(ui, kit::TITLE_H, |ui| {
        ui.label(
            egui::RichText::new("Engines, last 60 readings")
                .size(13.5)
                .strong(),
        );
        widgets::info_mark(
            ui,
            "One line per engine type that did any work. 24 h and 7 days show the busiest engine per minute or hour.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let options = [Range::Week, Range::Day, Range::Recent].map(|r| (r, r.label()));
            widgets::segmented(ui, &mut range, &options);
        });
    });
    app.vitals.view.range = range;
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
    let _ = time_chart(ui, ui.id().with("gpu-live"), &chart, size);
}

fn stored_chart(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let mut range = app.vitals.view.range;
    let rings = app.vitals.rings.clone();
    let lines = [Series {
        label: "GPU",
        pick: history::gpu,
        style: Style::Area,
        color: theme::series(ui, 0),
    }];
    let spec = ChartSpec {
        title: "GPU over time",
        help: "The busiest engine type, per minute or hour.",
        lines: &lines,
        unit: Unit::Percent,
        y_max: Some(100.0),
        height,
    };
    kit::history_chart(ui, &mut range, &rings, &spec);
    app.vitals.view.range = range;
}

fn overview(app: &mut SweepLoomApp, ui: &mut egui::Ui, g: &GpuNow) {
    gpu_devices::strip(app, ui, g);
    kpi_row(app, ui, g);
    ui.add_space(GAP);
    let height = ui.available_height();
    if app.vitals.view.range == Range::Recent && !app.vitals.extra.engines.is_empty() {
        live_chart(app, ui, height);
    } else {
        stored_chart(app, ui, height);
    }
}
