//! One row of the flows table: tinted cells with the content of each column.

use std::time::SystemTime;

use eframe::egui::{self, Color32, RichText, Sense, Ui};
use egui_extras::TableRow;

use super::ctx::NetCtx;
use super::domain;
use super::flow_last;
use super::flow_rows::{FlowCol, FlowRow};
use super::flow_tint::{self, Tint, TintInput};
use super::flows_cols::Slot;
use super::fmt;
use super::service_names;
use super::watch_at::WatchAt;
use crate::theme;
use crate::watch::{AlertBrief, AlertId};
use crate::widgets;

/// Inputs that are the same for every row of a frame.
pub(super) struct Env<'a> {
    pub now: SystemTime,
    /// The latest sample: the Last active and Age columns count from here.
    pub sample: SystemTime,
    /// What the process link says: it opens the Inspector, or narrows the scope.
    pub link_tip: &'static str,
    pub started: Option<SystemTime>,
    pub merged: bool,
    pub ctx: &'a NetCtx<'a>,
}

/// What a row reported.
#[derive(Default)]
pub(super) struct RowOut {
    /// The Process cell was clicked.
    pub process: bool,
    /// Any other cell was clicked.
    pub clicked: bool,
    /// Any cell was double-clicked.
    pub double: bool,
    /// The pointer is over the row.
    pub hovered: bool,
    /// The Watch marker of the row was clicked: its top alert.
    pub alert: Option<AlertId>,
    /// Where each cell was drawn, for the click tests.
    #[cfg(test)]
    pub cells: Vec<(FlowCol, egui::Rect)>,
}

/// The tint rule that applies to a row.
pub(super) fn tint_of(row: &FlowRow, selected: bool) -> Tint {
    flow_tint::classify(&TintInput {
        selected,
        closed: row.closed,
        loopback: row.loopback,
        proto: row.proto,
        state: row.state,
        local_port: row.local_port,
        remote_port: row.remote_port,
    })
}

/// Paint every cell of `row`.
pub(super) fn paint_row(
    trow: &mut TableRow<'_, '_>,
    slots: &[Slot],
    row: &FlowRow,
    selected: bool,
    hovered: bool,
    env: &Env,
) -> RowOut {
    let mut out = RowOut::default();
    let tint = tint_of(row, selected);
    for (index, slot) in slots.iter().enumerate() {
        let (_rect, response) = trow.col(|ui| {
            let fill = flow_tint::fill(ui, tint, hovered);
            let rect = ui.max_rect();
            ui.painter().rect_filled(rect, 0.0, fill);
            if selected && index == 0 {
                let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
                ui.painter().rect_filled(bar, 0.0, theme::accent());
            }
            ui.add_space(8.0);
            let ink = flow_tint::ink(ui, row.closed);
            if slot_content(ui, slot.col, row, ink, env, &mut out.alert) {
                out.process = true;
            }
        });
        #[cfg(test)]
        out.cells.push((slot.col, _rect));
        out.clicked |= response.clicked();
        out.double |= response.double_clicked();
        out.hovered |= response.hovered();
    }
    out.clicked &= !out.process && out.alert.is_none();
    out.process &= out.alert.is_none();
    out
}

fn text(ui: &mut Ui, value: impl Into<String>, ink: Color32) -> egui::Response {
    ui.add(
        egui::Label::new(RichText::new(value).color(ink))
            .truncate()
            .selectable(false),
    )
}

fn mono(ui: &mut Ui, value: &str, ink: Color32) -> egui::Response {
    let rich = RichText::new(value).monospace().size(12.5).color(ink);
    ui.add(egui::Label::new(rich).truncate().selectable(false))
}

/// Draw one cell. Returns true when the Process cell was clicked.
fn slot_content(
    ui: &mut Ui,
    col: FlowCol,
    row: &FlowRow,
    ink: Color32,
    env: &Env,
    alert: &mut Option<AlertId>,
) -> bool {
    match col {
        FlowCol::Last => last_cell(ui, row, ink, env),
        FlowCol::First => first_cell(ui, row, ink, env),
        FlowCol::Process => return process_cell(ui, row, ink, env, alert),
        FlowCol::Proto => {
            text(
                ui,
                if row.proto == sweeploom_core::NetProto::Tcp {
                    "TCP"
                } else {
                    "UDP"
                },
                ink,
            );
        }
        FlowCol::Service => {
            text(ui, &row.service, ink);
        }
        FlowCol::Local => {
            mono(ui, &row.local, ink);
        }
        FlowCol::Remote => {
            mono(ui, &row.remote, ink).on_hover_text(&row.remote);
        }
        FlowCol::Host => host_cell(ui, row, ink),
        FlowCol::State => state_cell(ui, row, env),
        FlowCol::Age => {
            let end = row.closed_at.unwrap_or(env.sample);
            text(ui, fmt::age(fmt::since(row.first_seen, end)), ink);
        }
        FlowCol::In if env.merged => {
            text(
                ui,
                format!("{} / {}", fmt::bytes(row.rx), fmt::bytes(row.tx)),
                ink,
            );
        }
        FlowCol::In => {
            text(ui, fmt::bytes(row.rx), ink);
        }
        FlowCol::Out => {
            text(ui, fmt::bytes(row.tx), ink);
        }
        FlowCol::Rate => {
            text(ui, row.rate.map_or_else(|| "-".to_owned(), fmt::rate), ink);
        }
    }
    false
}

/// `now`, `4 s`, `2 m`, `1 h`; the hover has the clock time and the first sighting.
fn last_cell(ui: &mut Ui, row: &FlowRow, ink: Color32, env: &Env) {
    text(ui, flow_last::text(&row.last, env.sample), ink).on_hover_text(flow_last::tip(
        &row.last,
        row.first_seen,
        row.preexisting,
    ));
}

fn first_cell(ui: &mut Ui, row: &FlowRow, ink: Color32, env: &Env) {
    let clock = fmt::clock(row.first_seen);
    if row.preexisting {
        mono(ui, &format!("\u{2264}{clock}"), ink)
            .on_hover_text("Already open when SweepLoom started watching");
        return;
    }
    let from = env.started.unwrap_or(row.first_seen);
    let after = fmt::offset(fmt::since(from, row.first_seen));
    mono(ui, &clock, ink).on_hover_text(format!(
        "First seen {after} after SweepLoom started watching"
    ));
}
/// The destination group of a row, when it has a name.
fn row_group(row: &FlowRow) -> Option<String> {
    (row.host != "-" && !row.host.is_empty()).then(|| super::dest_group(&row.host))
}

/// The alert to show for a row: the highest severity, then the newest, among
/// the alerts about this connection (its destination), not every alert of its app.
fn top_alert(watch: &WatchAt, row: &FlowRow) -> Option<AlertBrief> {
    watch.flow_alert(row.owner, row.key.remote, row_group(row).as_deref())
}

/// A 3-px bar at the left of the process cell in the tone of the row's alert.
/// Hover names the alert; a click opens it.
fn marker(
    ui: &mut Ui,
    watch: &WatchAt,
    row: &FlowRow,
    tone: theme::Tone,
    alert: &mut Option<AlertId>,
) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(3.0, super::flows_table::ROW_H - 8.0),
        Sense::click(),
    );
    let color = theme::tone(ui, tone);
    ui.painter().rect_filled(rect, theme::RADIUS_SM, color);
    let response = widgets::pointer(response).on_hover_ui(|ui| {
        let title = top_alert(watch, row).map_or_else(|| "Watch alert".to_owned(), |a| a.title);
        ui.label(title);
    });
    if response.clicked() {
        *alert = top_alert(watch, row).map(|a| a.id);
    }
}

fn process_cell(
    ui: &mut Ui,
    row: &FlowRow,
    ink: Color32,
    env: &Env,
    alert: &mut Option<AlertId>,
) -> bool {
    ui.spacing_mut().item_spacing.x = 6.0;
    if let Some(watch) = env.ctx.alerts()
        && let Some(mark) = watch.mark_flow_to(row.owner, row.key.remote, row_group(row).as_deref())
    {
        marker(ui, &watch, row, mark.severity.tone(), alert);
    }
    // The icon and the name are one link: a hand, an underline and a tooltip say so.
    let start = ui.cursor().min;
    let icon = env.ctx.icon(row.owner);
    crate::brand::show_marked(ui, &row.process, None, icon.as_deref(), 14.0);
    let shown = service_names::display(&row.process, &row.hosted);
    let name = ui.add(
        egui::Label::new(RichText::new(format!("{shown} {}", row.pid)).color(ink))
            .truncate()
            .selectable(false),
    );
    let cell = ui.max_rect();
    let area = egui::Rect::from_min_max(
        egui::pos2(start.x, cell.top()),
        egui::pos2(name.rect.right(), cell.bottom()),
    );
    let response = ui.interact(area, ui.id().with("process-link"), Sense::click());
    if response.hovered() {
        let line = egui::Stroke::new(1.0_f32, ink);
        ui.painter()
            .hline(name.rect.x_range(), name.rect.bottom() - 1.0, line);
    }
    widgets::pointer(response)
        .on_hover_ui(|ui| {
            let full = format!("{} \u{00b7} pid {}", row.process, row.pid);
            ui.label(RichText::new(full).strong());
            if let Some(list) = service_names::listing(&row.hosted) {
                ui.label(list);
            }
            ui.label(RichText::new(env.link_tip).color(theme::muted(ui)));
        })
        .clicked()
}

fn host_cell(ui: &mut Ui, row: &FlowRow, ink: Color32) {
    let response = text(ui, &row.host, ink);
    if row.host == "-" {
        return;
    }
    let remote: Option<std::net::SocketAddr> = row.remote.parse().ok();
    response.on_hover_ui(|ui| {
        ui.label(&row.host);
        if let Some(remote) = remote {
            let source = domain::source_label(domain::name_source(&remote));
            ui.label(RichText::new(format!("Name from: {source}")).color(theme::muted(ui)));
        }
    });
}

fn state_cell(ui: &mut Ui, row: &FlowRow, env: &Env) {
    let held = fmt::since(row.state_since, env.now).as_secs();
    let tone = if row.closed {
        theme::Tone::Muted
    } else {
        flow_tint::state_tone(row.state, held)
    };
    widgets::pill(ui, flow_tint::state_label(row.state), tone);
}
