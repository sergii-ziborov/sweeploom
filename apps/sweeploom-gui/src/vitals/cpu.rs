//! CPU modal: Overview (KPIs, history, load by workload, busiest processes when roomy) and the
//! tab dispatch. Cores, Details and Apps live in their own files.

use eframe::egui;
use sweeploom_hostperf::CpuExtra;

use super::bodies::Head;
use super::kit::{self, ChartSpec, GAP, Kpi, Series, kpi};
use super::{Tab, cpu_apps, cpu_cores, cpu_details, history};
use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::theme::{self, Tone};
use crate::widgets::series::{Style, Unit};
use crate::widgets::{self, cpu_cores as core_history};

/// Body height from which the Overview adds the busiest processes.
const ROOMY: f32 = 420.0;
/// The load-by-workload block: title, bar and one legend line.
const WORKLOAD_H: f32 = 60.0;

/// Load now: the host reading, else the process snapshot's figure.
pub(super) fn load(app: &SweepLoomApp) -> f32 {
    app.vitals
        .latest()
        .and_then(|n| n.reading.cpu.total_pct)
        .or_else(|| app.snapshot.as_ref().map(|s| s.cpu.usage_percent))
        .unwrap_or(0.0)
}

fn load_tone(now: f32) -> Tone {
    if now >= 85.0 {
        Tone::Warn
    } else {
        Tone::Neutral
    }
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let now = load(app);
    let mut parts = Vec::new();
    if let Some(n) = app.vitals.latest() {
        let cpu = &n.info.cpu;
        if cpu.logical_cores > 0 {
            parts.push(format!("{} logical cores", cpu.logical_cores));
        }
        if let (Some(p), Some(e)) = (cpu.performance_cores, cpu.efficiency_cores) {
            parts.push(format!("{p}P + {e}E"));
        }
        if let Some(mhz) = n.reading.cpu.clock_mhz {
            parts.push(kit::ghz(Some(mhz)));
        }
        if let Some(p) = n.reading.cpu.processes {
            parts.push(format!("{p} processes"));
        }
        if !cpu.model.is_empty() {
            parts.push(cpu.model.clone());
        }
    }
    Head {
        glyph: Glyph::Cpu,
        subtitle: parts.join(" · "),
        value: format!("{now:.0} % now"),
        tone: load_tone(now),
    }
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui, tab: Tab) {
    match tab {
        Tab::Cores => cpu_cores::cores(app, ui),
        Tab::Details => cpu_details::details(app, ui),
        Tab::Apps => cpu_apps::apps(app, ui),
        _ => overview(app, ui),
    }
}

fn kpi_row(ui: &mut egui::Ui, now: f32, avg: f32, peak: f32, cpu: &CpuExtra) {
    let threads = match (cpu.processes, cpu.threads) {
        (Some(p), Some(t)) => format!("{p} / {}", kit::group_digits(u64::from(t))),
        (Some(p), None) => p.to_string(),
        _ => "—".into(),
    };
    let handles = cpu
        .handles
        .map_or("—".into(), |h| kit::group_digits(u64::from(h)));
    let items = [
        Kpi {
            tone: load_tone(now),
            ..kpi(
                "Now",
                format!("{now:.0} %"),
                format!("{} kernel", kit::pct(cpu.kernel_pct)),
                "Share of all logical processors busy in the last interval. Kernel is time spent in the OS itself.",
            )
        },
        kpi(
            "Average 10 min",
            format!("{avg:.0} %"),
            "mean of the live ring".into(),
            "Mean load over the last ten minutes of samples.",
        ),
        kpi(
            "Peak 10 min",
            format!("{peak:.0} %"),
            "highest sample".into(),
            "The busiest single sample in the last ten minutes.",
        ),
        kpi(
            "Clock",
            kit::ghz(cpu.clock_mhz),
            format!("base {}", kit::ghz(cpu.base_mhz)),
            "Average effective clock now, against the rated base clock. Above base is turbo; well below base under load is throttling.",
        ),
        kpi(
            "Processes / threads",
            threads,
            format!("{handles} handles"),
            "Programs running and the threads they use. Handles are open OS objects (files, keys, events).",
        ),
    ];
    kit::kpis(ui, &items);
}

fn chart(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let mut range = app.vitals.view.range;
    let rings = app.vitals.rings.clone();
    let lines = [
        Series {
            label: "CPU (mean)",
            pick: history::cpu,
            style: Style::Area,
            color: theme::series(ui, 0),
        },
        Series {
            label: "CPU (peak)",
            pick: history::cpu_max,
            style: Style::MaxLine,
            color: theme::tone(ui, Tone::Caution),
        },
    ];
    let shown = if range == super::Range::Recent {
        &lines[..1]
    } else {
        &lines[..]
    };
    let spec = ChartSpec {
        title: "Total CPU",
        help: "Load of all logical processors. 24 h and 7 days show the minute or hour mean as an area and the busiest sample as a thin line.",
        lines: shown,
        unit: Unit::Percent,
        y_max: Some(100.0),
        height,
    };
    kit::history_chart(ui, &mut range, &rings, &spec);
    app.vitals.view.range = range;
}

fn workload(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let cores = core_history::history(ui.ctx()).cores.len().max(1);
    let (aside, segments) = super::workload::cpu_segments(app, ui, cores);
    widgets::row(ui, 18.0, |ui| {
        ui.label(
            egui::RichText::new("Load by workload")
                .size(12.5)
                .color(theme::muted(ui)),
        );
        widgets::info_mark(
            ui,
            "CPU of the sessions SweepLoom groups (agents, dev servers, MCP servers, browsers), summed per family.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(ui, &aside)
        });
    });
    ui.add_space(4.0);
    widgets::segment_bar(ui, &segments, 10.0);
    ui.add_space(4.0);
    widgets::legend_line(ui, &segments);
}

fn overview(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let now = load(app);
    let roomy = ui.available_height() >= ROOMY;
    let rings = &app.vitals.rings;
    let at = rings
        .fast
        .iter()
        .next_back()
        .map_or_else(kit::now_s, |p| p.at);
    let (avg, peak) = rings
        .recent_stats(at, 600, history::cpu)
        .unwrap_or((now, now));
    let cpu = app
        .vitals
        .latest()
        .map(|n| n.reading.cpu.clone())
        .unwrap_or_default();
    kpi_row(ui, now, avg, peak, &cpu);
    ui.add_space(GAP);
    let chart_h = if roomy {
        200.0
    } else {
        (ui.available_height() - GAP - WORKLOAD_H).max(120.0)
    };
    chart(app, ui, chart_h);
    ui.add_space(GAP);
    workload(app, ui);
    if roomy {
        ui.add_space(GAP);
        cpu_apps::busiest(app, ui);
    }
}
