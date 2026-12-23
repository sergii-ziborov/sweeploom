//! The header status pill and its widest width.

use eframe::egui::{self, Color32, Stroke};

use super::paint;
use crate::app::SweepLoomApp;
use crate::theme;
/// Width of the widest status pill, so the strip never reflows when the status changes.
///
/// The Paused text is reserved only while rewound, so the strip is unchanged while live.
pub(super) fn pill_max(ui: &egui::Ui, rewound: bool) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        "Observation gap".to_owned(),
        egui::FontId::proportional(12.5),
        Color32::WHITE,
    );
    let widest = galley.size().x + 34.0;
    if rewound {
        widest.max(super::status_paused::pill_reserve(ui))
    } else {
        widest
    }
}

/// Draw the pill. True when it was clicked while Paused: back to live.
pub(super) fn header_status(ui: &mut egui::Ui, app: &SweepLoomApp) -> bool {
    if let Some(pill) = crate::rewind::pill(app) {
        return super::status_paused::show(ui, app, &pill);
    }
    live_status(ui, app);
    false
}

fn live_status(ui: &mut egui::Ui, app: &SweepLoomApp) {
    let dark = ui.visuals().dark_mode;
    let (text, color, busy) = if app.apply_rx.is_some() {
        (
            "Cleaning up".to_owned(),
            paint::status_color(dark, [133, 86, 15], [240, 196, 110]),
            true,
        )
    } else if app.scan_rx.is_some() {
        (
            scan_label(app.scan_entries),
            paint::status_color(dark, [29, 107, 71], [120, 220, 160]),
            true,
        )
    } else if app.observation_gap() {
        (
            "Observation gap".to_owned(),
            paint::status_color(dark, [166, 61, 39], [250, 150, 120]),
            false,
        )
    } else {
        (
            "Live".to_owned(),
            paint::status_color(dark, [29, 107, 71], [120, 220, 160]),
            false,
        )
    };
    let font = egui::FontId::proportional(12.5);
    let room = pill_max(ui, false) - 34.0;
    let mut galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), color);
    if galley.size().x > room {
        // The strip budgets one width for every live status: a long count drops its noun.
        let short = text.trim_end_matches(" items").to_owned();
        galley = ui.painter().layout_no_wrap(short, font, color);
    }
    let size = egui::vec2(galley.size().x + 34.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        13.0,
        theme::lerp(theme::chrome(), color, 0.14),
        Stroke::new(1.0_f32, theme::lerp(theme::chrome(), color, 0.4)),
        egui::StrokeKind::Inside,
    );
    let pulse = if busy {
        let t = ui.input(|input| input.time) as f32;
        0.55 + 0.45 * (t * 3.0).sin().abs()
    } else {
        1.0
    };
    painter.circle_filled(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        3.5,
        color.gamma_multiply(pulse),
    );
    painter.galley(
        egui::pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let tip = format!(
        "Theme: {} · Power: {}",
        app.prefs.theme.label(),
        app.prefs.power.label()
    );
    if app.scan_rx.is_some() && app.apply_rx.is_none() {
        scan_menu(&response.on_hover_text(tip), app);
    } else {
        response.on_hover_text(tip);
    }
    if busy {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
}

/// "Scanning · 1.2M items".
fn scan_label(entries: u64) -> String {
    format!("Scanning · {} items", compact(entries))
}

/// 999, 12.3K, 1.2M.
fn compact(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{:.1}K", count as f64 / 1_000.0),
        _ => format!("{:.1}M", count as f64 / 1_000_000.0),
    }
}

/// What the scan pill's menu asked for. The header is drawn from a shared reference, so the
/// answer waits in egui's memory until [`take_scan_act`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScanAct {
    /// Show the Explorer.
    Open,
    /// Stop the walk.
    Stop,
}

fn scan_act_id() -> egui::Id {
    egui::Id::new("scan-pill-act")
}

/// The pill's menu: progress, Open Explorer, Stop scan.
fn scan_menu(response: &egui::Response, app: &SweepLoomApp) {
    let progress = crate::format::scan_progress(
        &app.scan_root,
        app.scan_entries,
        app.scan_bytes,
        &app.scan_hint,
    );
    egui::Popup::menu(response).show(|ui| {
        ui.label(progress);
        ui.separator();
        if ui.button("Open Explorer").clicked() {
            set_scan_act(ui.ctx(), ScanAct::Open);
            ui.close();
        }
        if ui.button("Stop scan").clicked() {
            set_scan_act(ui.ctx(), ScanAct::Stop);
            ui.close();
        }
    });
}

fn set_scan_act(ctx: &egui::Context, act: ScanAct) {
    ctx.data_mut(|data| data.insert_temp(scan_act_id(), Some(act)));
}

/// The menu choice made since the last call, once.
pub(super) fn take_scan_act(ctx: &egui::Context) -> Option<ScanAct> {
    ctx.data_mut(|data| data.remove_temp::<Option<ScanAct>>(scan_act_id()).flatten())
}
