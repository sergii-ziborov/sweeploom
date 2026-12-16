//! The devices of the GPU modal: the strip at the top of Overview (one row per graphics adapter,
//! the NPU, and any device Windows reports as not working) and the facts of GPU › Engines (load,
//! memory, driver, problems, engines and the busiest processes of each adapter).

use std::collections::{HashMap, VecDeque};

use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, UiBuilder, vec2};
use sweeploom_core::ProcessKey;
use sweeploom_hostperf::{AdapterKind, DriverInfo, GpuAdapter, GpuNow, MemPool};

use super::gpu_issues::{self, IssueLine};
use super::kit::{self, Fact, fact, fact_text, group};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets;

/// Height of one row of the strip.
const ROW_H: f32 = 26.0;
/// Rows the strip draws at most; the Engines tab lists every device.
const MAX_ROWS: usize = 5;
const CHIP_W: f32 = 92.0;
const LOAD_W: f32 = 52.0;
const MEM_W: f32 = 176.0;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// One device of the strip.
pub(super) struct Device<'a> {
    pub a: &'a GpuAdapter,
    /// Present, but Windows runs no adapter for it.
    pub offline: bool,
}

/// Graphics adapters, then the NPU, then the devices that do not work.
pub(super) fn devices(g: &GpuNow) -> Vec<Device<'_>> {
    let on = |a| Device { a, offline: false };
    let off = |a| Device { a, offline: true };
    g.adapters
        .iter()
        .map(on)
        .chain(g.npu.iter().map(on))
        .chain(g.offline.iter().map(off))
        .collect()
}

/// The chip of a device.
pub(super) fn kind_word(d: &Device<'_>) -> &'static str {
    if d.offline {
        return "Not working";
    }
    match d.a.kind {
        AdapterKind::Integrated => "Integrated",
        AdapterKind::Discrete => "Discrete",
        AdapterKind::Software => "Software",
        AdapterKind::Npu => "NPU",
        AdapterKind::Unknown => "GPU",
    }
}

fn kind_tone(d: &Device<'_>) -> Tone {
    match (d.offline, d.a.kind) {
        (true, _) => Tone::Warn,
        (_, AdapterKind::Software) => Tone::Muted,
        _ => Tone::Info,
    }
}

/// The short name; a device that does not run and has no name is a "Display device".
pub(super) fn device_name(d: &Device<'_>) -> String {
    if d.offline && d.a.name.is_none() {
        "Display device".to_owned()
    } else {
        d.a.short_name()
    }
}

/// "2.4 GB of 31.5 GB shared" or "1.1 GB of 8 GB VRAM"; "—" without sizes.
pub(super) fn mem_long(a: &GpuAdapter) -> String {
    let mem = a.memory();
    let Some(total) = mem.total.filter(|t| *t > 0) else {
        return "\u{2014}".to_owned();
    };
    let word = match mem.pool {
        MemPool::Shared => "shared",
        MemPool::Dedicated => "VRAM",
    };
    format!(
        "{} of {} {word}",
        format_bytes(mem.used.unwrap_or(0)),
        format_bytes(total)
    )
}

/// "32.0.101.8991 · Aug 2026 · Intel"; "—" when nothing is known.
pub(super) fn driver_text(d: &DriverInfo) -> String {
    let date = d.date.and_then(|(y, m, _)| {
        let month = MONTHS.get(usize::from(m).checked_sub(1)?)?;
        Some(format!("{month} {y}"))
    });
    let provider = d.provider.as_deref().map(|p| {
        p.trim_end_matches(" Corporation")
            .trim_end_matches(" Corp.")
            .trim_end_matches(", Inc.")
            .to_owned()
    });
    let parts: Vec<String> = [d.version.clone(), date, provider]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        "\u{2014}".to_owned()
    } else {
        parts.join(" \u{b7} ")
    }
}

/// The line of load samples that belongs to a device.
fn load_line<'a>(app: &'a SweepLoomApp, d: &Device<'_>) -> Option<&'a VecDeque<f32>> {
    match d.a.kind {
        _ if d.offline => None,
        AdapterKind::Npu => app.vitals.npu_line(),
        _ => app.vitals.gpu_line(&d.a.luid),
    }
}

/// The time of the latest reading, unix seconds (the fake host runs on its own clock).
fn now_unix(app: &SweepLoomApp) -> u64 {
    app.vitals
        .latest()
        .map_or_else(|| u64::from(kit::now_s()), |n| n.reading.at_ms / 1000)
}

/// Every problem of a device.
pub(super) fn issues_of(app: &SweepLoomApp, d: &Device<'_>) -> Vec<IssueLine> {
    gpu_issues::lines(d.a, load_line(app, d), now_unix(app))
}

/// How many problems all devices have together (the badge of Overview).
pub(super) fn issue_count(app: &SweepLoomApp, g: &GpuNow) -> usize {
    devices(g).iter().map(|d| issues_of(app, d).len()).sum()
}

/// Draw `add` in a clipped column of the row.
fn cell(ui: &mut egui::Ui, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child);
}

fn text(ui: &egui::Ui, s: &str, strong: bool) -> egui::Label {
    let mut rich = RichText::new(s).size(13.0);
    if strong {
        rich = rich.strong().color(ui.visuals().strong_text_color());
    }
    egui::Label::new(rich).truncate()
}

fn device_row(app: &SweepLoomApp, ui: &mut egui::Ui, d: &Device<'_>) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    ui.painter().rect_filled(
        rect.shrink2(vec2(0.0, 1.0)),
        theme::RADIUS as f32,
        theme::inset(ui),
    );
    let inner = rect.shrink2(vec2(8.0, 3.0));
    let name_w = (inner.width() * 0.26).clamp(110.0, 230.0);
    let col = |from: f32, width: f32| {
        Rect::from_min_size(
            egui::pos2(inner.left() + from, inner.top()),
            vec2(width, inner.height()),
        )
    };
    let load_x = CHIP_W + 6.0 + name_w;
    let mem_x = load_x + LOAD_W;
    let issue_x = mem_x + MEM_W + 6.0;
    let lines = issues_of(app, d);
    cell(ui, col(0.0, CHIP_W), |ui| {
        widgets::pill(ui, kind_word(d), kind_tone(d));
    });
    let name = device_name(d);
    cell(ui, col(CHIP_W + 6.0, name_w - 6.0), |ui| {
        ui.add(text(ui, &name, true));
    });
    let load = if d.offline {
        "\u{2014}".to_owned()
    } else {
        format!("{:.0} %", d.a.total_pct)
    };
    cell(ui, col(load_x, LOAD_W), |ui| {
        ui.add(text(ui, &load, false));
    });
    let mem = if d.offline {
        "not running".to_owned()
    } else {
        mem_long(d.a)
    };
    cell(ui, col(mem_x, MEM_W), |ui| {
        ui.add(egui::Label::new(RichText::new(mem).size(12.5).color(theme::muted(ui))).truncate());
    });
    let room = (inner.width() - issue_x).max(0.0);
    if let Some(first) = lines.first() {
        let more = lines.len() - 1;
        let said = if more == 0 {
            first.text.clone()
        } else {
            format!("{} (+{more})", first.text)
        };
        cell(ui, col(issue_x, room), |ui| {
            let color = theme::tone(ui, first.tone);
            ui.add(egui::Label::new(RichText::new(said).size(12.5).color(color)).truncate());
        });
    }
    let hover: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
    if !hover.is_empty() {
        response.on_hover_text(hover.join("\n"));
    }
}

/// The strip: one row per device, then a gap.
pub(super) fn strip(app: &SweepLoomApp, ui: &mut egui::Ui, g: &GpuNow) {
    let list = devices(g);
    if list.is_empty() {
        return;
    }
    for d in list.iter().take(MAX_ROWS) {
        device_row(app, ui, d);
    }
    ui.add_space(kit::GAP);
}

/// Name of each process id, from the latest snapshot.
pub(super) type Names = HashMap<u32, (ProcessKey, String)>;

fn pool_facts(rows: &mut Vec<Fact>, a: &GpuAdapter) {
    let mem = a.memory();
    let full = mem
        .used
        .zip(mem.total)
        .is_some_and(|(u, t)| t > 0 && u.saturating_mul(10) >= t.saturating_mul(9));
    let tone = if full { Tone::Caution } else { Tone::Neutral };
    let used_of = format!(
        "{} of {}",
        kit::bytes(Some(mem.used.unwrap_or(0))),
        kit::bytes(mem.total)
    );
    let help = match mem.pool {
        MemPool::Shared => {
            "Shared memory: system RAM this adapter borrows. It has little of its own."
        }
        MemPool::Dedicated => {
            "Video memory (VRAM) on the card; the pool that counts for this adapter."
        }
    };
    rows.push(Fact {
        tone,
        ..fact("Memory", used_of, help)
    });
    match (mem.pool, mem.reserved) {
        (MemPool::Shared, Some(reserved)) => rows.push(fact(
            "Set aside at boot",
            kit::bytes(Some(reserved)),
            "The slice of memory reserved for this adapter when the PC starts.",
        )),
        (MemPool::Dedicated, _) => rows.push(fact(
            "Shared memory",
            format!(
                "{} of {}",
                kit::bytes(Some(a.shared_used.unwrap_or(0))),
                kit::bytes(a.shared_total)
            ),
            "System RAM this card may also use when its own memory is full.",
        )),
        (MemPool::Shared, None) => {}
    }
}

fn issue_facts(rows: &mut Vec<Fact>, lines: &[IssueLine]) {
    for l in lines {
        rows.push(fact_text("Problem", &l.short, l.text.clone(), l.tone));
    }
}

fn process_facts(rows: &mut Vec<Fact>, a: &GpuAdapter, names: &Names) {
    for p in a.procs.iter().take(3) {
        let who = names
            .get(&p.pid)
            .map_or_else(|| format!("PID {}", p.pid), |(_, n)| n.clone());
        let mem = p.dedicated.unwrap_or(0) + p.shared.unwrap_or(0);
        rows.push(fact(
            format!("Process \u{b7} {who}"),
            format!("{:.1} % \u{b7} {}", p.total_pct, format_bytes(mem)),
            "One of the busiest processes on this adapter: load, then memory it holds.",
        ));
    }
}

fn adapter_facts(
    rows: &mut Vec<Fact>,
    i: usize,
    d: &Device<'_>,
    lines: &[IssueLine],
    names: &Names,
) {
    let a = d.a;
    rows.push(group(&format!(
        "GPU {i} \u{b7} {} \u{b7} {}",
        a.short_name(),
        kind_word(d)
    )));
    rows.push(fact(
        "Load",
        format!("{:.1} %", a.total_pct),
        "Busiest engine type of this adapter.",
    ));
    pool_facts(rows, a);
    rows.push(fact_text(
        "Driver",
        a.driver
            .version
            .clone()
            .unwrap_or_else(|| "\u{2014}".into()),
        driver_text(&a.driver),
        Tone::Neutral,
    ));
    issue_facts(rows, lines);
    for e in &a.engines {
        rows.push(Fact {
            tone: if e.pct >= 90.0 {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            ..fact(
                format!("\u{b7} {}", e.kind),
                format!("{:.1} %", e.pct),
                "Load of one engine type, summed over every process using it.",
            )
        });
    }
    process_facts(rows, a, names);
    rows.push(fact(
        "Adapter id",
        a.luid.clone(),
        "The locally unique id Windows gives this adapter.",
    ));
}

fn offline_facts(rows: &mut Vec<Fact>, d: &Device<'_>, lines: &[IssueLine]) {
    rows.push(group(&format!("{} \u{b7} not working", device_name(d))));
    issue_facts(rows, lines);
    rows.push(fact_text(
        "Driver",
        d.a.driver
            .version
            .clone()
            .unwrap_or_else(|| "\u{2014}".into()),
        driver_text(&d.a.driver),
        Tone::Neutral,
    ));
    if let Some(id) = &d.a.pnp_id {
        rows.push(fact(
            "Device id",
            id.clone(),
            "The Plug and Play id Device Manager shows for this device.",
        ));
    }
}

/// Every fact of the Engines tab: a block per graphics adapter, then the devices that do not work.
pub(super) fn engine_rows(app: &SweepLoomApp, g: &GpuNow, names: &Names) -> Vec<Fact> {
    let mut rows = Vec::new();
    let mut i = 0;
    for d in devices(g).iter().filter(|d| d.a.kind != AdapterKind::Npu) {
        let lines = issues_of(app, d);
        if d.offline {
            offline_facts(&mut rows, d, &lines);
        } else {
            adapter_facts(&mut rows, i, d, &lines, names);
            i += 1;
        }
    }
    rows
}

#[cfg(test)]
#[path = "gpu_devices_tests.rs"]
mod tests;
