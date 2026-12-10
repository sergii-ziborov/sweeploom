//! Per-flow timeline: a strip of states over the last five minutes, with the
//! bytes plot above it when the OS counts them. The strip never needs bytes.

use std::time::SystemTime;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Ui, vec2};
use sweeploom_core::NetState;

use super::flow_history::{BUCKET_S, FlowHistory, FlowRecord, WINDOW, bucket_of};
use super::flow_rows::is_loopback_flow;
use super::flow_tint::{self, TintInput};
use crate::theme::{self, Tone};
use crate::widgets;

/// Cells in the strip: one per 5 s over five minutes.
pub(crate) const CELLS: usize = (WINDOW.as_secs() / BUCKET_S) as usize;

/// What one 5 s cell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    /// State in the cell; `None` before the flow existed or after it closed.
    pub state: Option<NetState>,
    /// Bytes received in the cell.
    pub rx: u64,
    /// Bytes sent in the cell.
    pub tx: u64,
}

/// The 60 cells ending at `now_bucket`, oldest first. A bucket without a tick
/// inherits the state before it while the flow was alive.
#[must_use]
pub(crate) fn cells(record: &FlowRecord, now_bucket: u32) -> Vec<Cell> {
    let first = bucket_of(record.first_seen);
    let end = record.closed_at.map_or(now_bucket, bucket_of);
    let start = now_bucket.saturating_sub(CELLS as u32 - 1);
    let ticks: Vec<_> = record.ticks().collect();
    let mut carry = ticks
        .iter()
        .rev()
        .find(|tick| tick.bucket < start)
        .map(|tick| tick.state);
    let mut out = Vec::with_capacity(CELLS);
    for bucket in start..=now_bucket {
        let alive = bucket >= first && bucket <= end;
        let tick = ticks.iter().find(|tick| tick.bucket == bucket);
        if let Some(tick) = tick {
            carry = Some(tick.state);
        }
        out.push(match (alive, tick) {
            (false, _) => Cell {
                state: None,
                rx: 0,
                tx: 0,
            },
            (true, Some(tick)) => Cell {
                state: Some(tick.state),
                rx: u64::from(tick.rx),
                tx: u64::from(tick.tx),
            },
            (true, None) => Cell {
                state: carry.or(Some(record.state)),
                rx: 0,
                tx: 0,
            },
        });
    }
    out
}

fn cell_color(ui: &Ui, record: &FlowRecord, state: NetState) -> Option<Color32> {
    let tint = flow_tint::classify(&TintInput {
        selected: false,
        closed: false,
        loopback: is_loopback_flow(record),
        proto: record.key.proto,
        state,
        local_port: record.key.local.port(),
        remote_port: record.key.remote.map(|addr| addr.port()),
    });
    flow_tint::solid(ui, tint)
}

/// Draw the strip, and the bytes plot above it in bytes mode. Takes the full
/// width; height is 18 px, plus 48 px for the plot.
pub(crate) fn draw(ui: &mut Ui, history: &FlowHistory, record: &FlowRecord) {
    let now = history.now().unwrap_or_else(SystemTime::now);
    let cells = cells(record, bucket_of(now));
    let width = ui.available_width().max(60.0);
    if history.bytes_available() && record.rx_total.is_some() {
        plot(ui, width, &cells);
    }
    let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, theme::inset(ui));
    let step = rect.width() / CELLS as f32;
    for (index, cell) in cells.iter().enumerate() {
        let Some(color) = cell.state.and_then(|state| cell_color(ui, record, state)) else {
            continue;
        };
        let x = rect.left() + step * index as f32;
        let part = Rect::from_min_max(
            Pos2::new(x, rect.top() + 2.0),
            Pos2::new(x + step + 0.5, rect.bottom() - 2.0),
        );
        painter.rect_filled(part, 0.0, color);
    }
    ticks(ui, rect, record, &cells);
    if let Some(pos) = response.hover_pos() {
        let index = (((pos.x - rect.left()) / step) as usize).min(CELLS - 1);
        let ago = (CELLS - 1 - index) as u64 * BUCKET_S;
        let state = cells[index]
            .state
            .map_or("not open", flow_tint::state_label);
        response.on_hover_text(format!("{state} \u{00b7} {ago} s ago"));
    }
    axis(ui, width);
}

/// First-seen and last-seen ticks, and the closed marker.
fn ticks(ui: &Ui, rect: Rect, record: &FlowRecord, cells: &[Cell]) {
    let painter = ui.painter_at(rect.expand2(vec2(2.0, 0.0)));
    let step = rect.width() / CELLS as f32;
    let stroke = Stroke::new(2.0_f32, ui.visuals().strong_text_color());
    if let Some(first) = cells.iter().position(|cell| cell.state.is_some()) {
        let x = rect.left() + step * first as f32;
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            stroke,
        );
    }
    if record.is_closed()
        && let Some(last) = cells.iter().rposition(|cell| cell.state.is_some())
    {
        let x = rect.left() + step * (last + 1) as f32;
        let color = theme::tone(ui, Tone::Muted);
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(2.0_f32, color),
        );
    }
}

fn axis(ui: &mut Ui, width: f32) {
    let muted = theme::muted(ui);
    ui.allocate_ui(vec2(width, 14.0), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(egui::RichText::new("5 min ago").size(11.0).color(muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("now").size(11.0).color(muted));
            });
        });
    });
}

/// In as an area and Out as a line, shared x axis with the strip.
fn plot(ui: &mut Ui, width: f32, cells: &[Cell]) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
    let rx: Vec<f32> = cells.iter().map(|cell| cell.rx as f32).collect();
    let tx: Vec<f32> = cells.iter().map(|cell| cell.tx as f32).collect();
    let top = rx.iter().chain(&tx).copied().fold(1.0_f32, f32::max) * 1.1;
    let area = theme::tone(ui, Tone::Info).gamma_multiply(0.35);
    widgets::paint_dual_series(
        ui,
        rect,
        &rx,
        &tx,
        top,
        area,
        theme::tone(ui, Tone::Caution),
    );
    ui.add_space(2.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netview::flow_history::{FlowHistory, Source};
    use std::time::{Duration, UNIX_EPOCH};
    use sweeploom_core::{NetFlow, NetProto, NetworkSnapshot, ProcessKey};

    fn history(steps: &[(u64, bool)]) -> FlowHistory {
        let mut history = FlowHistory::default();
        let key = ProcessKey {
            pid: 3,
            started_at_unix_ms: 1,
        };
        for &(secs, present) in steps {
            let flows = if present {
                vec![NetFlow {
                    proto: NetProto::Tcp,
                    local: "10.0.0.2:50000".parse().unwrap(),
                    remote: Some("1.2.3.4:443".parse().unwrap()),
                    state: NetState::Established,
                    inbound: false,
                    host: "h".to_owned(),
                    rx_bytes: None,
                    tx_bytes: None,
                    link: None,
                }]
            } else {
                Vec::new()
            };
            let net = NetworkSnapshot {
                connections_available: true,
                flows,
                ..NetworkSnapshot::default()
            };
            let at = UNIX_EPOCH + Duration::from_secs(2_000_000 + secs);
            history.ingest_at(
                at,
                std::iter::once(Source {
                    key,
                    name: "n",
                    net: &net,
                }),
            );
        }
        history
    }

    #[test]
    fn the_strip_has_no_bytes_and_marks_life_only() {
        let history = history(&[(0, true), (60, true), (120, false), (125, false)]);
        let record = history.iter().next().unwrap();
        let now = bucket_of(history.now().unwrap());
        let out = cells(record, now);
        assert_eq!(out.len(), CELLS);
        let alive: Vec<usize> = (0..CELLS).filter(|&i| out[i].state.is_some()).collect();
        // Seen from the start (bucket now-25) until it closed at +120 s (bucket now-1).
        assert_eq!(alive.first(), Some(&(CELLS - 26)));
        assert_eq!(alive.last(), Some(&(CELLS - 2)));
        assert!(out.iter().all(|cell| cell.rx == 0 && cell.tx == 0));
        assert_eq!(out[CELLS - 1].state, None);
        // A gap between ticks inherits the state.
        assert_eq!(out[CELLS - 15].state, Some(NetState::Established));
    }
}
