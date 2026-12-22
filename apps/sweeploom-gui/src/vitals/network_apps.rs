//! Network › Apps: processes by bytes moved (when the flow table has bytes) or by open connections,
//! with remote hosts and the connection states. A row opens the Inspector on its Network tab.

use std::collections::{BTreeMap, HashMap, HashSet};

use eframe::egui;
use sweeploom_core::ProcessKey;

use super::kit::{self, GAP};
use super::rows::{AppRow, Col, app_table};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::inspect::{InspectTab, Subject};
use crate::theme::Tone;
use crate::widgets;

const COLS: &[Col] = &[
    ("Open", 56.0),
    ("Remotes", 66.0),
    ("Moved", 180.0),
    ("Down now", 96.0),
];

#[derive(Default)]
struct PerApp {
    name: String,
    open: usize,
    remotes: HashSet<String>,
    rx: u64,
    tx: u64,
    rate: (f64, f64),
}

/// Per process totals and the count of connections per state.
fn gather(app: &SweepLoomApp) -> (HashMap<ProcessKey, PerApp>, BTreeMap<String, usize>) {
    let mut per: HashMap<ProcessKey, PerApp> = HashMap::new();
    let mut states: BTreeMap<String, usize> = BTreeMap::new();
    for f in app.net.flows.iter().filter(|f| !f.is_closed()) {
        *states.entry(format!("{:?}", f.state)).or_default() += 1;
        let entry = per.entry(f.key.owner).or_default();
        entry.name.clone_from(&f.process);
        entry.open += 1;
        if !f.host.is_empty() {
            entry.remotes.insert(f.host.clone());
        }
        entry.rx += f.rx_total.unwrap_or(0);
        entry.tx += f.tx_total.unwrap_or(0);
        if let Some((r, t)) = f.last_rate {
            entry.rate = (entry.rate.0 + r, entry.rate.1 + t);
        }
    }
    (per, states)
}

fn rows(per: HashMap<ProcessKey, PerApp>, bytes: bool, order: &mut Vec<ProcessKey>) -> Vec<AppRow> {
    let rank = |p: &PerApp| {
        if bytes { p.rx + p.tx } else { p.open as u64 }
    };
    order.retain(|key| per.contains_key(key));
    let known: HashSet<_> = order.iter().copied().collect();
    let mut new: Vec<_> = per
        .keys()
        .filter(|key| !known.contains(*key))
        .copied()
        .collect();
    new.sort_by(|a, b| rank(&per[b]).cmp(&rank(&per[a])).then_with(|| a.cmp(b)));
    order.extend(new);
    order
        .iter()
        .map(|key| {
            let p = &per[key];
            AppRow {
                subject: Some(Subject::Process(*key)),
                title: p.name.clone(),
                cells: vec![
                    p.open.to_string(),
                    p.remotes.len().to_string(),
                    if bytes {
                        format!("{} down · {} up", format_bytes(p.rx), format_bytes(p.tx))
                    } else {
                        "—".into()
                    },
                    if bytes {
                        kit::rate(p.rate.0)
                    } else {
                        "—".into()
                    },
                ],
                tone: Tone::Neutral,
                spark: Vec::new(),
                hover: p
                    .remotes
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n"),
            }
        })
        .collect()
}

pub(super) fn apps(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if crate::edition::STORE {
        kit::empty(
            ui,
            "The App Store edition cannot see other apps' connections; the Overview tab has the totals.",
        );
        return;
    }
    let bytes = app.net.flows.bytes_available();
    let (per, states) = gather(app);
    let summary: Vec<String> = states.iter().map(|(s, n)| format!("{n} {s}")).collect();
    let how = if bytes {
        "Initial order: bytes · live rows stay in place"
    } else {
        "Initial order: open connections · live rows stay in place (bytes need the capture helper)"
    };
    let states = if summary.is_empty() {
        "none".to_owned()
    } else {
        summary.join(", ")
    };
    widgets::row(ui, 24.0, |ui| {
        widgets::caption(ui, format!("{how} · connections by state: {states}"));
    });
    ui.add_space(GAP);
    let rows = rows(per, bytes, &mut app.vitals.view.net_apps_order);
    if rows.is_empty() {
        kit::empty(ui, "No open connections right now.");
        return;
    }
    app_table(app, ui, "vitals-net-apps", COLS, &rows, InspectTab::Network);
}

#[cfg(test)]
#[path = "network_apps_tests.rs"]
mod tests;
