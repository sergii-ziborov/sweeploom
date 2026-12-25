//! Shared presentation for the read-only Workspace inventories.

use std::time::Duration;

use eframe::egui::{self, RichText};
use sweeploom_core::ProcessSnapshot;

use crate::app::SweepLoomApp;

pub(super) fn matches(search: &str, fields: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    search.split_whitespace().all(|term| {
        fields
            .iter()
            .any(|field| field.to_lowercase().contains(term))
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DetailTab {
    #[default]
    Overview,
    Resources,
}

pub(super) fn summary(ui: &mut egui::Ui, tiles: &[crate::widgets::StatTile]) {
    let _ = crate::widgets::tile_grid(ui, tiles, 142.0, 108.0, |ui, tile, size| {
        crate::widgets::stat_tile(ui, tile, size, false)
    });
}

pub(super) fn group_header(ui: &mut egui::Ui, title: &str, count: usize, running: Option<usize>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        crate::widgets::pill(ui, &count.to_string(), crate::theme::Tone::Muted);
        if let Some(running) = running.filter(|_| !title.eq_ignore_ascii_case("running")) {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{running} running"))
                        .small()
                        .color(crate::theme::muted(ui)),
                )
                .selectable(false),
            );
        }
    });
}

pub(super) fn primary_cell(
    ui: &mut egui::Ui,
    glyph: crate::icons::Glyph,
    title: &str,
    subtitle: &str,
    hover: &str,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = crate::theme::SM;
        let (icon, _) = ui.allocate_exact_size(egui::vec2(24.0, 32.0), egui::Sense::hover());
        crate::icons::paint(
            ui.painter(),
            glyph,
            egui::Rect::from_center_size(icon.center(), egui::vec2(20.0, 20.0)),
            crate::theme::accent(),
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(
                egui::Label::new(RichText::new(title).strong())
                    .truncate()
                    .selectable(false),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(subtitle)
                        .small()
                        .color(crate::theme::muted(ui)),
                )
                .truncate()
                .selectable(false),
            );
        });
        ui.allocate_ui_with_layout(
            ui.available_size(),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(RichText::new("›").size(18.0).color(crate::theme::muted(ui)))
                        .selectable(false),
                );
            },
        );
    })
    .response
    .on_hover_text(hover);
}

pub(super) fn state(ui: &mut egui::Ui, text: &str, tone: crate::theme::Tone) {
    let color = crate::theme::tone(ui, tone);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = crate::theme::XS;
        let (mark, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(mark.center(), 4.0, color);
        ui.add(
            egui::Label::new(RichText::new(text).color(color))
                .truncate()
                .selectable(false),
        );
    });
}

pub(super) fn loading(ui: &mut egui::Ui, text: &str) {
    placeholder(ui, text, true);
}

pub(super) fn empty(ui: &mut egui::Ui, text: &str) {
    placeholder(ui, text, false);
}

fn placeholder(ui: &mut egui::Ui, text: &str, busy: bool) {
    crate::widgets::fit::trailing(ui, 0.0, |ui, height| {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                ui.horizontal(|ui| {
                    if busy {
                        ui.spinner();
                    }
                    ui.label(text);
                });
            },
        );
    });
}

pub(super) fn issues(ui: &mut egui::Ui, issues: &[String]) {
    if issues.is_empty() {
        return;
    }
    crate::widgets::caption(
        ui,
        format!(
            "{} source warning(s). Available entries are still shown. {}",
            issues.len(),
            issues.join(" · ")
        ),
    );
    ui.add_space(crate::theme::SM);
}

pub(super) fn finish(response: egui::Response) -> egui::Response {
    super::browser_interactions::finish_row(response)
}

pub(super) fn cpu(ui: &mut egui::Ui, process: Option<&ProcessSnapshot>, shared: bool) {
    let Some(process) = process else {
        ui.label("—");
        return;
    };
    let cores = crate::widgets::logical_cores(ui.ctx());
    let suffix = if shared { " · host total" } else { "" };
    ui.label(crate::format::cpu_percent_label(process.cpu_percent, cores))
        .on_hover_text(format!(
            "{}{}",
            crate::format::cpu_hover(process.cpu_percent, cores),
            suffix
        ));
}

pub(super) fn memory(ui: &mut egui::Ui, process: Option<&ProcessSnapshot>, shared: bool) {
    let Some(process) = process else {
        ui.label("—");
        return;
    };
    ui.label(crate::format::format_bytes(process.rss_bytes))
        .on_hover_text(if shared {
            "Working set of the entire host process, shared with other services · host total"
        } else {
            "Current process working set"
        });
}

pub(super) fn disk(
    ui: &mut egui::Ui,
    process: Option<&ProcessSnapshot>,
    period: Option<Duration>,
    shared: bool,
) {
    let Some((process, period)) = process.zip(period).filter(|(_, period)| !period.is_zero())
    else {
        ui.label("—");
        return;
    };
    let read = rate(process.disk_read_delta, period);
    let write = rate(process.disk_write_delta, period);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(format!("R {read}"));
        ui.add(
            egui::Label::new(
                RichText::new(format!("W {write}"))
                    .small()
                    .color(crate::theme::muted(ui)),
            )
            .selectable(false),
        );
    })
    .response
    .on_hover_text(format!(
        "Read/write throughput since the previous process sample.{}",
        if shared {
            " Entire host process · host total."
        } else {
            ""
        }
    ));
}

pub(super) fn resources(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    process: Option<&ProcessSnapshot>,
    shared: bool,
) {
    let Some(process) = process else {
        crate::widgets::card(ui, |ui| {
            ui.strong("No live process");
            ui.add_space(crate::theme::XS);
            crate::widgets::caption(
                ui,
                "Not running or no matching process was observed. Resource metrics are unavailable, not zero.",
            );
        });
        return;
    };
    if shared {
        crate::widgets::card(ui, |ui| {
            ui.strong("Shared host · process totals");
            ui.add_space(crate::theme::XS);
            crate::widgets::caption(
                ui,
                "These resources belong to the whole host process and are shared by other services. They are not this service's exclusive consumption; never add them to other service rows.",
            );
        });
        ui.add_space(crate::theme::MD);
    }

    let cores = crate::widgets::logical_cores(ui.ctx());
    let disk = app.sample_period.filter(|period| !period.is_zero());
    let gpu = app
        .vitals
        .latest()
        .and_then(|now| now.reading.gpu.as_ref())
        .and_then(|gpu| gpu.per_pid.iter().find(|row| row.pid == process.pid))
        .map(|row| row.total_pct);
    let tile = |icon, label: &str, value: String, sub: String| crate::widgets::StatTile {
        icon: Some(icon),
        label: label.to_owned(),
        value,
        sub,
        tone: crate::theme::Tone::Neutral,
        viz: crate::widgets::TileViz::None,
    };
    let mut cpu = tile(
        crate::icons::Glyph::Cpu,
        "CPU",
        crate::format::cpu_percent_label(process.cpu_percent, cores),
        crate::format::cpu_cores_label(process.cpu_percent, cores),
    );
    if crate::format::cpu_is_hot(process.cpu_percent, cores) {
        cpu.tone = crate::theme::Tone::Warn;
    }
    let memory = tile(
        crate::icons::Glyph::Memory,
        "Memory",
        crate::format::format_bytes(process.rss_bytes),
        if shared {
            "Whole-host working set"
        } else {
            "Current working set"
        }
        .to_owned(),
    );
    let disk_tile = tile(
        crate::icons::Glyph::Disk,
        "Disk read",
        disk.map_or_else(
            || "—".to_owned(),
            |period| rate(process.disk_read_delta, period),
        ),
        disk.map_or_else(
            || "Waiting for next sample".to_owned(),
            |period| format!("{} write", rate(process.disk_write_delta, period)),
        ),
    );
    let network = tile(
        crate::icons::Glyph::Network,
        "Network received",
        crate::format::format_bytes(process.network.observed_rx_bytes),
        format!(
            "{} sent",
            crate::format::format_bytes(process.network.observed_tx_bytes)
        ),
    );
    let gpu_tile = tile(
        crate::icons::Glyph::Overview,
        "GPU",
        gpu.map_or_else(|| "—".to_owned(), |value| format!("{value:.1}%")),
        if gpu.is_some() {
            "Process engine total"
        } else {
            "No process GPU data"
        }
        .to_owned(),
    );
    let tiles = [cpu, memory, disk_tile, network, gpu_tile];
    let _ = crate::widgets::tile_grid(ui, &tiles, 148.0, 108.0, |ui, tile, size| {
        crate::widgets::stat_tile(ui, tile, size, false)
    });
}

pub(super) fn field(ui: &mut egui::Ui, label: &str, value: impl AsRef<str>) {
    let label_width = if ui.available_width() < 360.0 {
        96.0
    } else {
        132.0
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = crate::theme::MD;
        ui.allocate_ui_with_layout(
            egui::vec2(label_width, ui.spacing().interact_size.y),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).color(crate::theme::muted(ui)))
                        .selectable(false),
                );
            },
        );
        ui.add(egui::Label::new(value.as_ref()).wrap());
    });
    ui.add_space(crate::theme::SM);
}

pub(super) fn open_process(app: &mut SweepLoomApp, process: &ProcessSnapshot) {
    app.inspect.open(
        crate::inspect::Subject::Process(process.key),
        crate::inspect::InspectTab::Overview,
        None,
    );
}

pub(super) fn open_location(app: &mut SweepLoomApp, path: std::path::PathBuf) {
    match crate::edition::bridge::reveal(&[path]) {
        Ok(()) => app.action_message = Some("Opened in the system file manager.".to_owned()),
        Err(error) => app.action_message = Some(error),
    }
}

fn rate(bytes: u64, period: Duration) -> String {
    format!(
        "{}/s",
        crate::format::format_bytes((bytes as f64 / period.as_secs_f64()).round() as u64)
    )
}
