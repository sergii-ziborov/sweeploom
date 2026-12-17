//! The devices of the GPU modal: the strip at the top of Overview (one row per graphics adapter,
//! the NPU, and any device Windows reports as not working) and the facts of GPU › Engines (load,
//! memory, driver, problems, engines and the busiest processes of each adapter).

use std::collections::VecDeque;

use eframe::egui::{self, Align, Layout, Rect, RichText, Sense, UiBuilder, vec2};
use sweeploom_hostperf::{AdapterKind, DriverInfo, GpuAdapter, GpuNow, MemPool};

use super::gpu_issues::{self, IssueLine};
use super::kit;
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
    let parts = [d.version.clone()]
        .into_iter()
        .chain(driver_parts(d))
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>();
    if parts.is_empty() {
        "\u{2014}".to_owned()
    } else {
        parts.join(" \u{b7} ")
    }
}

/// "Aug 2026 · Intel": what `driver_text` says besides the version, for a
/// place that already shows the version. Empty when neither is known.
pub(super) fn driver_sub(d: &DriverInfo) -> String {
    driver_parts(d)
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The month and the brand of a driver.
fn driver_parts(d: &DriverInfo) -> [Option<String>; 2] {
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
    [date, provider]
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

pub(super) use super::gpu_facts::{Names, engine_rows};

#[cfg(test)]
#[path = "gpu_devices_tests.rs"]
mod tests;
