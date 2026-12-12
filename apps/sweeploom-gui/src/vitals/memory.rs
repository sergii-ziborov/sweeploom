//! Memory modal: Overview (composition, pressure, commit and page file, history, leak suspects when
//! roomy) and the tab dispatch. Composition, Apps and Hardware live in their own files.

use eframe::egui::{self, RichText};
use sweeploom_hostperf::{MemParts, Pressure};

use super::bodies::Head;
use super::kit::{self, ChartSpec, GAP, Series};
use super::{Tab, history, memory_apps, memory_hw, memory_parts};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::icons::Glyph;
use crate::theme::{self, Tone};
use crate::widgets::series::{Style, Unit};
use crate::widgets::{self, Segment};

/// Body height from which the Overview adds the leak suspects.
const ROOMY: f32 = 420.0;

/// The latest memory parts, or the process snapshot's totals.
pub(super) fn parts(app: &SweepLoomApp) -> MemParts {
    if let Some(n) = app.vitals.latest().filter(|n| n.reading.mem.total > 0) {
        return n.reading.mem.clone();
    }
    let m = app.snapshot.as_ref().map(|s| s.memory).unwrap_or_default();
    MemParts {
        total: m.total_bytes,
        available: m
            .available_bytes
            .max(m.total_bytes.saturating_sub(m.used_bytes)),
        ..MemParts::default()
    }
}

/// Tone of a pressure level.
pub(super) fn tone(pressure: Pressure) -> Tone {
    match pressure {
        Pressure::High => Tone::Warn,
        Pressure::Elevated => Tone::Caution,
        Pressure::Normal => Tone::Ok,
        Pressure::Unknown => Tone::Neutral,
    }
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let mem = parts(app);
    let used = mem.used();
    let mut subtitle = format!(
        "{} available of {} · pressure {}",
        format_bytes(mem.available),
        format_bytes(mem.total),
        mem.pressure.label().to_lowercase()
    );
    if !mem.pressure_why.is_empty() {
        subtitle = format!("{subtitle} · {}", mem.pressure_why);
    }
    Head {
        glyph: Glyph::Memory,
        subtitle,
        value: format!(
            "{:.0} % used",
            used as f64 * 100.0 / mem.total.max(1) as f64
        ),
        tone: match tone(mem.pressure) {
            Tone::Ok => Tone::Neutral,
            other => other,
        },
    }
}

pub(super) fn body(app: &mut SweepLoomApp, ui: &mut egui::Ui, tab: Tab) {
    match tab {
        Tab::Composition => memory_parts::composition(app, ui),
        Tab::Hardware => memory_hw::hardware(app, ui),
        Tab::Apps => memory_apps::apps(app, ui),
        _ => overview(app, ui),
    }
}

fn seg(label: &str, bytes: u64, color: egui::Color32) -> Segment {
    Segment {
        label: label.into(),
        value: bytes as f64,
        detail: format_bytes(bytes),
        color,
    }
}

fn windows_segments(ui: &egui::Ui, mem: &MemParts, detail: bool, out: &mut Vec<Segment>) {
    out.push(seg(
        "In use",
        mem.in_use.unwrap_or_else(|| mem.used()),
        theme::series(ui, 0),
    ));
    out.push(seg(
        "Modified",
        mem.modified.unwrap_or(0),
        theme::tone(ui, Tone::Caution),
    ));
    let split = [
        ("Standby (core)", mem.standby_core, 0.75),
        ("Standby (normal)", mem.standby_normal, 0.55),
        ("Standby (reserve)", mem.standby_reserve, 0.35),
    ];
    if detail && split.iter().any(|(_, part, _)| part.is_some()) {
        for (label, part, t) in split {
            if let Some(bytes) = part.filter(|b| *b > 0) {
                out.push(seg(label, bytes, theme::seq(ui, t)));
            }
        }
    } else if let Some(standby) = mem.standby {
        out.push(seg("Standby (cache)", standby, theme::seq(ui, 0.55)));
    }
    out.push(seg("Free", mem.free.unwrap_or(0), theme::inset(ui)));
    if detail && let Some(reserved) = mem.hardware_reserved.filter(|b| *b > 0) {
        out.push(seg("Hardware reserved", reserved, theme::series_rest(ui)));
    }
}

/// The composition bar: Task Manager's parts on Windows, Activity Monitor's on macOS, `free`'s on
/// Linux. `detail` splits standby by priority and adds the hardware reservation.
pub(super) fn segments(ui: &egui::Ui, mem: &MemParts, detail: bool) -> Vec<Segment> {
    let mut out = Vec::new();
    if mem.modified.is_some() && mem.standby.is_some() && mem.free.is_some() {
        windows_segments(ui, mem, detail, &mut out);
    } else if let (Some(wired), Some(appmem)) = (mem.wired, mem.app) {
        out.push(seg("App", appmem, theme::series(ui, 0)));
        out.push(seg("Wired", wired, theme::series(ui, 2)));
        out.push(seg(
            "Compressed",
            mem.compressed.unwrap_or(0),
            theme::series(ui, 3),
        ));
        out.push(seg(
            "Cached files",
            mem.cached.unwrap_or(0),
            theme::seq(ui, 0.5),
        ));
        out.push(seg("Free", mem.free.unwrap_or(0), theme::inset(ui)));
    } else {
        let cache = mem.cached.unwrap_or(0);
        out.push(seg("Used", mem.used(), theme::series(ui, 0)));
        if cache > 0 {
            out.push(seg("Cache", cache, theme::seq(ui, 0.5)));
        }
        out.push(seg(
            "Free",
            mem.available.saturating_sub(cache),
            theme::inset(ui),
        ));
    }
    out
}

fn meter(ui: &mut egui::Ui, label: &str, used: Option<u64>, total: Option<u64>, help: &str) {
    let (Some(used), Some(total)) = (used, total.filter(|t| *t > 0)) else {
        return;
    };
    let share = used as f32 / total as f32;
    let color = if share >= 0.9 {
        theme::tone(ui, Tone::Warn)
    } else {
        theme::series(ui, 1)
    };
    ui.vertical(|ui| {
        ui.set_width((ui.available_width() / 2.0 - GAP).max(120.0));
        let text = format!("{label} {} of {}", format_bytes(used), format_bytes(total));
        ui.label(RichText::new(text).size(12.5)).on_hover_text(help);
        ui.add_space(4.0);
        widgets::meter(ui, share, color, ui.available_width(), 6.0);
    });
}

fn composition_row(ui: &mut egui::Ui, mem: &MemParts, compressed: Option<u64>) {
    let segs = segments(ui, mem, false);
    let why = if mem.pressure_why.is_empty() {
        "The OS gives no pressure signal."
    } else {
        mem.pressure_why.as_str()
    };
    widgets::row(ui, 20.0, |ui| {
        ui.label(RichText::new("Composition").size(13.5).strong());
        widgets::info_mark(
            ui,
            "In use: held by programs and the OS. Modified: changed pages waiting to be written out. Standby: cached files and code ready for reuse, given back instantly when needed. Free: unused.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = format!("Pressure {}", mem.pressure.label().to_lowercase());
            widgets::pill(ui, &label, tone(mem.pressure)).on_hover_text(why);
            if let Some(c) = compressed.filter(|c| *c > 0) {
                widgets::caption(ui, format!("{} compressed ·", format_bytes(c)));
            }
        });
    });
    ui.add_space(6.0);
    widgets::segment_bar(ui, &segs, 14.0);
    ui.add_space(6.0);
    widgets::legend_line(ui, &segs);
}

fn chart(app: &mut SweepLoomApp, ui: &mut egui::Ui, height: f32) {
    let mut range = app.vitals.view.range;
    let rings = app.vitals.rings.clone();
    let lines = [
        Series {
            label: "In use",
            pick: history::mem,
            style: Style::Area,
            color: theme::series(ui, 0),
        },
        Series {
            label: "Committed",
            pick: history::commit,
            style: Style::Line,
            color: theme::series(ui, 1),
        },
        Series {
            label: page_word(),
            pick: history::swap,
            style: Style::Dashed,
            color: theme::tone(ui, Tone::Caution),
        },
    ];
    let spec = ChartSpec {
        title: "Memory over time",
        help: "In use as an area; committed memory and the page file as lines.",
        lines: &lines,
        unit: Unit::Bytes,
        y_max: None,
        height,
    };
    kit::history_chart(ui, &mut range, &rings, &spec);
    app.vitals.view.range = range;
}

fn faults_line(ui: &mut egui::Ui, mem: &MemParts) {
    let faults = if cfg!(target_os = "macos") {
        "Pageins"
    } else {
        "Hard faults"
    };
    let rate = |v: Option<f32>| kit::per_s(v.map(f64::from));
    widgets::row(ui, 20.0, |ui| {
        widgets::caption(
            ui,
            format!(
                "{faults} {} · all page faults {} · pages written out {}",
                rate(mem.faults_ps),
                rate(mem.page_faults_ps),
                rate(mem.pages_out_ps),
            ),
        );
        widgets::info_mark(
            ui,
            "Hard faults read pages back from disk; sustained hundreds per second make everything feel slow. Most page faults are soft and served from RAM.",
        );
    });
}

fn overview(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let mem = parts(app);
    let roomy = ui.available_height() >= ROOMY;
    composition_row(ui, &mem, mem.compressed.or(app.vitals.compressed));
    ui.add_space(GAP);
    ui.horizontal(|ui| {
        ui.set_height(36.0);
        let commit = if cfg!(target_os = "linux") {
            "Committed"
        } else {
            "Commit"
        };
        meter(ui, commit, mem.commit_used, mem.commit_limit, "Memory promised to programs, against RAM plus page file. At the limit new allocations fail.");
        meter(ui, page_word(), mem.swap_used, mem.swap_total, "Memory moved to disk. Steady growth under load means RAM is short.");
    });
    if roomy {
        faults_line(ui, &mem);
    }
    ui.add_space(GAP);
    let height = if roomy { 220.0 } else { ui.available_height() };
    chart(app, ui, height);
    if roomy {
        ui.add_space(GAP);
        memory_apps::suspects(app, ui);
    }
}

/// "Page file", "Swap".
pub(super) fn page_word() -> &'static str {
    if cfg!(windows) { "Page file" } else { "Swap" }
}
