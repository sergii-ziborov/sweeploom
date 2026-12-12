//! Network modal: Overview (rates now, today's totals, peaks, history, the interfaces) and the tab
//! dispatch. Adapters and Apps live in their own files.

use eframe::egui;
use sweeploom_hostperf::IfKind;

use super::bodies::Head;
use super::kit::{self, ChartSpec, GAP, Series, kpi};
use super::rows::{AppRow, Col, app_table};
use super::{HostNow, Tab, history, network_adapters, network_apps};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::icons::Glyph;
use crate::inspect::InspectTab;
use crate::theme::{self, Tone};
use crate::widgets::series::{Style, Unit};

const IF_COLS: &[Col] = &[
    ("Type", 80.0),
    ("Link", 90.0),
    ("Down", 100.0),
    ("Up", 100.0),
    ("Since boot", 90.0),
];

/// Word for an interface kind.
pub(crate) fn kind_word(kind: IfKind) -> &'static str {
    kind.label()
}

/// Link speed as "1.2 Gbit/s".
pub(super) fn link(bps: Option<u64>) -> String {
    match bps {
        Some(b) if b >= 1_000_000_000 => format!("{:.1} Gbit/s", b as f64 / 1e9),
        Some(b) if b > 0 => format!("{:.0} Mbit/s", b as f64 / 1e6),
        _ => "—".into(),
    }
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let (rx, tx, names) = app.vitals.latest().map_or((0.0, 0.0, String::new()), |n| {
        let names: Vec<String> = n
            .reading
            .net
            .iter()
            .map(|i| format!("{} ({})", i.name, kind_word(i.kind)))
            .collect();
        (n.rx_bps, n.tx_bps, names.join(", "))
    });
    let names = if names.is_empty() {
        "no active interface".to_owned()
    } else {
        names
    };
    Head {
        glyph: Glyph::Network,
        subtitle: format!("↑ {} · {names}", kit::rate(tx)),
        value: format!("↓ {}", kit::rate(rx)),
        tone: Tone::Neutral,
    }
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui, tab: Tab) {
    match tab {
        Tab::Adapters => network_adapters::adapters(app, ui),
        Tab::Apps => network_apps::apps(app, ui),
        _ => overview(app, ui),
    }
}

fn kpi_row(app: &SweepLoomApp, ui: &mut egui::Ui, now: &HostNow) {
    let rings = &app.vitals.rings;
    let at = rings
        .fast
        .iter()
        .next_back()
        .map_or_else(kit::now_s, |p| p.at);
    let (rx_today, tx_today) = rings.bytes_since(at - at % 86_400);
    let peak = app.vitals.extra.peak;
    kit::kpis(
        ui,
        &[
            kpi(
                "Down now",
                kit::rate(now.rx_bps),
                "all hardware links".into(),
                "Bytes received per second over every physical adapter (Wi-Fi, Ethernet, cellular, VPN).",
            ),
            kpi(
                "Up now",
                kit::rate(now.tx_bps),
                "all hardware links".into(),
                "Bytes sent per second.",
            ),
            kpi(
                "Today",
                format!("↓ {}", format_bytes(rx_today)),
                format!("↑ {}", format_bytes(tx_today)),
                "Bytes moved since midnight (UTC), from the per-minute history.",
            ),
            kpi(
                "Peak",
                format!("↓ {}", kit::rate(peak.0)),
                format!("↑ {}", kit::rate(peak.1)),
                "Fastest one-second rates since the sampler started.",
            ),
        ],
    );
}

fn chart(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let mut range = app.vitals.view.range;
    let rings = app.vitals.rings.clone();
    let lines = [
        Series {
            label: "Down",
            pick: history::down,
            style: Style::Area,
            color: theme::tone(ui, Tone::Info),
        },
        Series {
            label: "Up",
            pick: history::up,
            style: Style::Line,
            color: theme::tone(ui, Tone::Ok),
        },
    ];
    let spec = ChartSpec {
        title: "Throughput",
        help: "Down as an area, up as a line, over every hardware interface.",
        lines: &lines,
        unit: Unit::BytesPerSec,
        y_max: None,
        height,
    };
    kit::history_chart(ui, &mut range, &rings, &spec);
    app.vitals.view.range = range;
}

fn interface_rows(app: &SweepLoomApp, now: &HostNow) -> Vec<AppRow> {
    let rates = &app.vitals.extra.if_rates;
    now.reading
        .net
        .iter()
        .map(|i| {
            let (rx, tx) = rates.get(&i.id).copied().unwrap_or_default();
            AppRow {
                subject: None,
                title: i.name.clone(),
                cells: vec![
                    kind_word(i.kind).into(),
                    link(i.speed_bps),
                    format!("↓ {}", kit::rate(rx)),
                    format!("↑ {}", kit::rate(tx)),
                    format_bytes(i.rx + i.tx),
                ],
                tone: Tone::Neutral,
                spark: Vec::new(),
                hover: "Click for addresses, gateway, DNS and Wi-Fi".into(),
            }
        })
        .collect()
}

fn overview(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let Some(now) = app.vitals.latest().cloned() else {
        kit::empty(ui, "Collecting the first reading…");
        return;
    };
    kpi_row(app, ui, &now);
    ui.add_space(GAP);
    let roomy = ui.available_height() > 420.0;
    chart(app, ui, if roomy { 220.0 } else { 150.0 });
    ui.add_space(GAP);
    let rows = interface_rows(app, &now);
    if rows.is_empty() {
        kit::empty(ui, "No hardware interface is up.");
        return;
    }
    if app_table(
        app,
        ui,
        "vitals-net-ifs",
        IF_COLS,
        &rows,
        InspectTab::Network,
    )
    .is_some()
    {
        app.vitals.set_tab(Tab::Adapters);
    }
}
