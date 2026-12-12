//! GPU › Engines (load per adapter and engine type, dedicated and shared memory) and GPU › Apps
//! (load, busiest engine and memory per process; a row opens the Inspector over the modal).

use std::collections::HashMap;

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_hostperf::{GpuAdapter, GpuNow};

use super::kit::{self, Fact, fact, group};
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::inspect::{InspectTab, Subject};
use crate::theme::Tone;

const COLS: &[Col] = &[
    ("Load", 64.0),
    ("Engine", 100.0),
    ("Dedicated", 80.0),
    ("Shared", 76.0),
    ("Committed", 80.0),
];

fn adapter_facts(rows: &mut Vec<Fact>, i: usize, a: &GpuAdapter) {
    let name = a.name.clone().unwrap_or_else(|| a.luid.clone());
    rows.push(group(&format!("GPU {i} · {name}")));
    rows.push(fact(
        "Load",
        format!("{:.1} %", a.total_pct),
        "Busiest engine type of this adapter.",
    ));
    rows.push(fact(
        "Dedicated memory",
        format!(
            "{} of {}",
            kit::bytes(a.dedicated_used),
            kit::bytes(a.dedicated_total)
        ),
        "Video memory on the card in use. Integrated GPUs have little and borrow shared memory.",
    ));
    rows.push(fact(
        "Shared memory",
        format!(
            "{} of {}",
            kit::bytes(a.shared_used),
            kit::bytes(a.shared_total)
        ),
        "System RAM the GPU uses.",
    ));
    rows.push(fact(
        "Adapter id",
        a.luid.clone(),
        "The locally unique id Windows gives this adapter.",
    ));
    for e in &a.engines {
        rows.push(Fact {
            tone: if e.pct >= 90.0 {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            ..fact(
                format!("· {}", e.kind),
                format!("{:.1} %", e.pct),
                "Load of one engine type, summed over every process using it.",
            )
        });
    }
}

/// Every fact of the Engines tab.
pub(super) fn engine_rows(g: &GpuNow) -> Vec<Fact> {
    let mut rows = Vec::new();
    for (i, a) in g.adapters.iter().enumerate() {
        adapter_facts(&mut rows, i, a);
    }
    rows
}

pub(super) fn engines(ui: &mut egui::Ui, g: &GpuNow) {
    kit::facts(ui, "vitals-gpu-engines", &engine_rows(g));
}

fn rows(app: &SweepLoomApp, g: &GpuNow) -> Vec<AppRow> {
    let keys: HashMap<u32, (ProcessKey, String)> = app
        .snapshot
        .as_ref()
        .map(|s| {
            s.processes
                .iter()
                .map(|p| (p.pid, (p.key, p.name.clone())))
                .collect()
        })
        .unwrap_or_default();
    let mut list = g.per_pid.clone();
    list.sort_by(|a, b| b.total_pct.total_cmp(&a.total_pct));
    list.iter()
        .map(|p| {
            let known = keys.get(&p.pid);
            let top = p
                .engines
                .iter()
                .max_by(|a, b| a.pct.total_cmp(&b.pct))
                .map_or("—".into(), |e| e.kind.clone());
            let engines: Vec<String> = p
                .engines
                .iter()
                .map(|e| format!("{} {:.1} %", e.kind, e.pct))
                .collect();
            AppRow {
                subject: known.map(|(k, _)| Subject::Process(*k)),
                title: known.map_or_else(|| format!("PID {}", p.pid), |(_, n)| n.clone()),
                cells: vec![
                    format!("{:.1} %", p.total_pct),
                    top,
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
