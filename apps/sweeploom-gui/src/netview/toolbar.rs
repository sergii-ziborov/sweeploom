//! Toolbar over the flows table and the map: summary, filter, toggles, pause
//! and the color legend. Shared by the Network screen and the Inspector.

use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};

use super::ModalNet;
use super::ModalView;
use super::ctx::{NetCtx, RewindCtx};
use super::flow_rows::Summary;
use super::flow_tint;
use crate::theme::{self, Tone};
use crate::widgets;

/// What the toolbar offers.
#[derive(Clone, Copy)]
pub(crate) struct Bar {
    /// Show the `[Flows|Map]` switch (the modal; the screen has header tabs).
    pub switcher: bool,
    /// The map is showing: weight and map loopback instead of filter and closed.
    pub map: bool,
}

/// What the toolbar asks of the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolbarAct {
    /// Freeze the screens at now.
    Pause,
    /// Back to live.
    Resume,
}

/// Width above which summary and controls share one row.
const ONE_ROW: f32 = 900.0;

/// Draw the toolbar. The Pause button of the screen is the timeline's pause when
/// the timeline is on; it comes back as the act to run.
pub(crate) fn draw(
    ui: &mut Ui,
    ctx: &NetCtx,
    state: &mut ModalNet,
    summary: Summary,
    bar: Bar,
) -> Option<ToolbarAct> {
    ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
    let mut act = None;
    if ui.available_width() >= ONE_ROW {
        ui.horizontal(|ui| {
            summary_text(ui, ctx, summary);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.horizontal(|ui| act = controls(ui, ctx, state, bar, false));
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| summary_text(ui, ctx, summary));
        ui.horizontal_wrapped(|ui| act = controls(ui, ctx, state, bar, true));
    }
    act
}

fn summary_text(ui: &mut Ui, ctx: &NetCtx, summary: Summary) {
    let text = format!(
        "{} open \u{00b7} {} listening \u{00b7} {} closed (5 min)",
        summary.open, summary.listening, summary.closed
    );
    ui.label(RichText::new(text).size(12.5).color(theme::muted(ui)));
    if ctx.history.truncated() {
        widgets::pill(
            ui,
            "Some processes have more connections than SweepLoom reads",
            Tone::Caution,
        )
        .on_hover_text("SweepLoom reads at most 1,024 sockets per process, fewer on macOS.");
    }
}

/// One control of the row, in the order it reads left to right.
#[derive(Clone, Copy)]
enum Control {
    Switcher,
    Weight,
    MapLoopback,
    Filter,
    Loopback,
    Closed,
    Listeners,
    Pause,
    Legend,
}

fn plan(ctx: &NetCtx, bar: Bar) -> Vec<Control> {
    let mut plan = Vec::new();
    if bar.switcher {
        plan.push(Control::Switcher);
    }
    if bar.map {
        if ctx.history.bytes_available() {
            plan.push(Control::Weight);
        }
        plan.push(Control::MapLoopback);
    } else {
        plan.extend([
            Control::Filter,
            Control::Loopback,
            Control::Closed,
            Control::Listeners,
        ]);
    }
    plan.push(Control::Pause);
    if !bar.map {
        plan.push(Control::Legend);
    }
    plan
}

/// Draws left to right in a wrapped row. A right-to-left parent (the one-row
/// layout) places each widget left of the last, so the plan runs backwards.
fn controls(
    ui: &mut Ui,
    ctx: &NetCtx,
    state: &mut ModalNet,
    bar: Bar,
    narrow: bool,
) -> Option<ToolbarAct> {
    let mut act = None;
    let mut plan = plan(ctx, bar);
    if ui.layout().prefer_right_to_left() {
        plan.reverse();
    }
    for control in plan {
        match control {
            Control::Switcher => {
                let options = [(ModalView::Map, "Sankey"), (ModalView::Flows, "Flows")];
                widgets::segmented(ui, &mut state.view, &options);
            }
            Control::Weight => {
                let options = [(true, "Bytes"), (false, "Connections")];
                widgets::segmented(ui, &mut state.bytes_weight, &options);
            }
            Control::MapLoopback => {
                widgets::check_label(ui, &mut state.map_loopback, "Loopback");
            }
            Control::Filter => filter_field(ui, state, narrow),
            Control::Loopback => {
                widgets::check_label(ui, &mut state.loopback, "Loopback");
            }
            Control::Closed => {
                widgets::check_label(ui, &mut state.closed, "Closed");
            }
            Control::Listeners => {
                widgets::check_label(ui, &mut state.listeners, "Show listeners")
                    .on_hover_text("Sockets that only wait for connections have no remote peer. They are on the Ports tab.");
            }
            Control::Pause => act = pause_button(ui, ctx, state, bar),
            Control::Legend => legend_button(ui),
        }
    }
    act
}

/// The filter box; narrower in a narrow window, so one row holds every control.
fn filter_field(ui: &mut Ui, state: &mut ModalNet, narrow: bool) {
    let rtl = ui.layout().prefer_right_to_left();
    if rtl {
        clear_button(ui, state);
    }
    let edit = egui::TextEdit::singleline(&mut state.filter)
        .hint_text("Filter, e.g. port:443")
        .desired_width(if narrow { 136.0 } else { 170.0 });
    ui.add(edit);
    if !rtl {
        clear_button(ui, state);
    }
}

fn clear_button(ui: &mut Ui, state: &mut ModalNet) {
    if !state.filter.is_empty()
        && widgets::pointer(ui.small_button("\u{00d7}"))
            .on_hover_text("Clear filter")
            .clicked()
    {
        state.filter.clear();
    }
}

/// The timeline's pause: on the Network screen with the timeline on. The Inspector's
/// tab (it has the Flows/Map switch) keeps its own.
fn pause_button(ui: &mut Ui, ctx: &NetCtx, state: &mut ModalNet, bar: Bar) -> Option<ToolbarAct> {
    if let (Some(rewind), false) = (&ctx.rewind, bar.switcher) {
        return timeline_pause(ui, ctx, rewind);
    }
    let fresh = ctx.history.next_no().saturating_sub(state.pause_next_no);
    let label = match (state.paused, fresh) {
        (false, _) => "Pause".to_owned(),
        (true, 0) => "Paused".to_owned(),
        (true, 1) => "Paused \u{00b7} 1 new flow".to_owned(),
        (true, n) => format!("Paused \u{00b7} {n} new flows"),
    };
    let response = widgets::button(ui, &label, true).on_hover_text(if state.paused {
        "Resume live updates"
    } else {
        "Freeze rows, map and details"
    });
    if response.clicked() {
        state.paused = !state.paused;
        state.pause_next_no = ctx.history.next_no();
    }
    None
}

fn timeline_pause(ui: &mut Ui, ctx: &NetCtx, rewind: &RewindCtx) -> Option<ToolbarAct> {
    let paused = ctx.at.is_some();
    let label = match (paused, rewind.new_flows) {
        (false, _) => "Pause".to_owned(),
        (true, 0) => "Paused".to_owned(),
        (true, 1) => "Paused \u{00b7} 1 new flow".to_owned(),
        (true, n) => format!("Paused \u{00b7} {n} new flows"),
    };
    let tip = if paused {
        "Back to live"
    } else {
        "Freeze the timeline here. Sampling and Watch go on."
    };
    let clicked = widgets::button(ui, &label, true)
        .on_hover_text(tip)
        .clicked();
    clicked.then_some(if paused {
        ToolbarAct::Resume
    } else {
        ToolbarAct::Pause
    })
}

fn legend_button(ui: &mut Ui) {
    let response = widgets::button(ui, "Colors", true).on_hover_text("What the row colors mean");
    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(190.0);
            for (color, name) in flow_tint::legend(ui) {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(26.0, 14.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 3.0, color);
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        theme::card_stroke(ui),
                        egui::StrokeKind::Inside,
                    );
                    ui.label(name);
                });
            }
            ui.add_space(4.0);
            widgets::caption(ui, "Colors follow Wireshark's defaults.");
        });
}
