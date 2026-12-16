//! GPU › Engines (a block per adapter, see `gpu_devices`) and GPU › Apps (load, busiest engine, the
//! adapters it runs on and memory per process; a row opens the Inspector over the modal).

use eframe::egui;
use sweeploom_hostperf::GpuNow;

use super::gpu_devices::{self, Names};
use super::kit;
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::theme::Tone;

const COLS: &[Col] = &[
    ("Load", 58.0),
    ("Engine", 84.0),
    ("GPU", 140.0),
    ("Dedicated", 76.0),
    ("Shared", 70.0),
    ("Committed", 76.0),
];

/// Name and key of every process of the latest snapshot, by process id.
pub(super) fn names(app: &SweepLoomApp) -> Names {
    app.snapshot
        .as_ref()
        .map(|s| {
            s.processes
                .iter()
                .map(|p| (p.pid, (p.key, p.name.clone())))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn engines(app: &SweepLoomApp, ui: &mut egui::Ui, g: &GpuNow) {
    let rows = gpu_devices::engine_rows(app, g, &names(app));
    if rows.is_empty() {
        kit::empty(ui, "No graphics adapter is running.");
        return;
    }
    kit::facts(ui, "vitals-gpu-engines", &rows);
}

/// Short names of the adapters whose process list holds `pid`, joined with " + ".
fn adapters_of(g: &GpuNow, pid: u32) -> String {
    let on: Vec<String> = g
        .adapters
        .iter()
        .filter(|a| a.procs.iter().any(|p| p.pid == pid))
        .map(|a| a.short_name())
        .collect();
    if on.is_empty() {
        "\u{2014}".to_owned()
    } else {
        on.join(" + ")
    }
}

fn rows(app: &SweepLoomApp, g: &GpuNow) -> Vec<AppRow> {
    let keys = names(app);
    let mut list = g.per_pid.clone();
    list.sort_by(|a, b| b.total_pct.total_cmp(&a.total_pct));
    list.iter()
        .map(|p| {
            let known = keys.get(&p.pid);
            let top = p
                .engines
                .iter()
                .max_by(|a, b| a.pct.total_cmp(&b.pct))
                .map_or("\u{2014}".into(), |e| e.kind.clone());
            let mut engines: Vec<String> = p
                .engines
                .iter()
                .map(|e| format!("{} {:.1} %", e.kind, e.pct))
                .collect();
            engines.push(format!("On {}", adapters_of(g, p.pid)));
            AppRow {
                subject: known.map(|(k, _)| Subject::Process(*k)),
                title: known.map_or_else(|| format!("PID {}", p.pid), |(_, n)| n.clone()),
                cells: vec![
                    format!("{:.1} %", p.total_pct),
                    top,
                    adapters_of(g, p.pid),
                    kit::bytes(p.dedicated),
                    kit::bytes(p.shared),
                    kit::bytes(p.committed),
                ],
                tone: Tone::Neutral,
                spark: Vec::new(),
                hover: engines.join("\n"),
            }
        })
        .collect()
}

pub(super) fn apps(app: &mut SweepLoomApp, ui: &mut egui::Ui, g: &GpuNow) {
    let rows = rows(app, g);
    if rows.is_empty() {
        kit::empty(ui, "No process is using the GPU right now.");
        return;
    }
    app_table(
        app,
        ui,
        "vitals-gpu-apps",
        COLS,
        &rows,
        InspectTab::Overview,
    );
}
