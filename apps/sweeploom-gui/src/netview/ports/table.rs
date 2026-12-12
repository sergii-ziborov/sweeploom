//! The Ports table: one row per open port, most exposed first.

use std::time::SystemTime;

use eframe::egui::{self, Align, Layout, RichText, Sense, Ui};
use egui_extras::Column;
use sweeploom_network::{Exposure, FirewallVerdict, Scope};

use super::row::{Col, Row, RowId, SortKey};
use super::table_keys::{follow, keyboard};
use crate::icons::{self, Glyph};
use crate::netview::ctx::NetCtx;
use crate::netview::fmt;
use crate::theme::{self, Tone};
use crate::widgets;

/// Height of a body row.
pub(super) const ROW_H: f32 = 26.0;
/// Height of the header row.
pub(super) const HEADER_H: f32 = 26.0;

/// What a column shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Port,
    Proto,
    Process,
    Bind,
    Firewall,
    Exposure,
    Service,
    First,
}

impl Slot {
    fn title(self) -> &'static str {
        match self {
            Self::Port => "Port",
            Self::Proto => "Proto",
            Self::Process => "Process",
            Self::Bind => "Bound to",
            Self::Firewall => "Firewall",
            Self::Exposure => "Exposure",
            Self::Service => "Service",
            Self::First => "First seen",
        }
    }

    /// The sort a header click asks for; `Proto` does not sort.
    fn sort(self) -> Option<Col> {
        match self {
            Self::Port => Some(Col::Port),
            Self::Proto => None,
            Self::Process => Some(Col::Process),
            Self::Bind => Some(Col::Scope),
            Self::Firewall => Some(Col::Firewall),
            Self::Exposure => Some(Col::Exposure),
            Self::Service => Some(Col::Service),
            Self::First => Some(Col::First),
        }
    }

    fn width(self) -> Option<f32> {
        match self {
            Self::Port => Some(60.0),
            Self::Proto => Some(52.0),
            Self::Process => None,
            Self::Bind => Some(112.0),
            Self::Firewall => Some(150.0),
            Self::Exposure => Some(150.0),
            Self::Service => Some(128.0),
            Self::First => Some(84.0),
        }
    }
}

/// The columns that fit `width`. Narrow tables keep the verdict and drop the
/// facts the details pane repeats.
fn slots(width: f32) -> Vec<Slot> {
    use Slot::{Bind, Exposure, Firewall, First, Port, Process, Proto, Service};
    if width >= 900.0 {
        vec![
            Port, Proto, Process, Bind, Firewall, Exposure, Service, First,
        ]
    } else if width >= 700.0 {
        vec![Port, Proto, Process, Bind, Firewall, Exposure]
    } else {
        vec![Port, Proto, Process, Bind, Exposure]
    }
}

fn scope_tone(scope: Scope) -> Tone {
    match scope {
        Scope::Localhost => Tone::Muted,
        Scope::Lan => Tone::Info,
        Scope::Public | Scope::AllInterfaces => Tone::Caution,
    }
}

pub(super) fn exposure_tone(exposure: Exposure) -> Tone {
    match exposure {
        Exposure::LocalOnly => Tone::Ok,
        Exposure::Lan => Tone::Info,
        Exposure::Internet => Tone::Warn,
    }
}

fn verdict_tone(verdict: &FirewallVerdict) -> Tone {
    match verdict {
        FirewallVerdict::Blocked { .. } | FirewallVerdict::NoAllowRule => Tone::Ok,
        FirewallVerdict::DefaultAllow | FirewallVerdict::Off => Tone::Caution,
        FirewallVerdict::Unknown(_) => Tone::Muted,
        _ => Tone::Neutral,
    }
}

/// Draw the table. Selection and sort are written back; a double-click or
/// Enter returns the row to open.
pub(super) fn draw(
    ui: &mut Ui,
    ctx: &NetCtx,
    view: &[&Row],
    selected: &mut Option<RowId>,
    sort: &mut SortKey,
    height: f32,
    keys: bool,
) -> Option<RowId> {
    let slots = slots(ui.available_width());
    let mut open = None;
    let mut scroll_to = None;
    if keys && !ui.ctx().wants_keyboard_input() {
        let (moved, enter) = keyboard(ui, view, selected);
        scroll_to = moved;
        if enter {
            open = *selected;
        }
    }
    let scroll_to = follow(ui, view, selected, scroll_to);
    let now = SystemTime::now();
    let body_h = (height - HEADER_H - 4.0).max(ROW_H * 2.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let signature = slots
            .iter()
            .fold(0_u64, |acc, slot| acc * 31 + *slot as u64 + 1);
        let stale = changed(ui, signature);
        let mut table = widgets::table(ui, "ports-grid")
            .striped(false)
            .resizable(false)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .min_scrolled_height(body_h)
            .max_scroll_height(body_h);
        if stale {
            table.reset();
        }
        for slot in &slots {
            table = table.column(match slot.width() {
                Some(width) => Column::exact(width).clip(true),
                None => Column::remainder().at_least(120.0).clip(true),
            });
        }
        if let Some(index) = scroll_to {
            table = table.scroll_to_row(index, None);
        }
        table
            .header(HEADER_H, |mut header| {
                for slot in &slots {
                    header.col(|ui| header_cell(ui, *slot, sort));
                }
            })
            .body(|body| {
                body.rows(ROW_H, view.len(), |mut trow| {
                    let Some(row) = view.get(trow.index()) else {
                        return;
                    };
                    trow.set_selected(*selected == Some(row.id));
                    for slot in &slots {
                        trow.col(|ui| cell(ui, ctx, row, *slot, now));
                    }
                    let response = trow.response();
                    if response.clicked() || response.double_clicked() {
                        *selected = Some(row.id);
                    }
                    if response.double_clicked() {
                        open = Some(row.id);
                    }
                });
            });
    });
    open
}

/// The table keeps column widths by position; a different set of the same
/// size would inherit the wrong widths.
fn changed(ui: &Ui, signature: u64) -> bool {
    let id = ui.id().with("ports-slot-signature");
    let stale = ui.data(|data| data.get_temp::<u64>(id)) != Some(signature);
    ui.data_mut(|data| data.insert_temp(id, signature));
    stale
}

fn header_cell(ui: &mut Ui, slot: Slot, sort: &mut SortKey) {
    ui.add_space(8.0);
    let active = slot.sort().is_some_and(|col| col == sort.col);
    let color = if active {
        theme::accent()
    } else {
        ui.visuals().strong_text_color()
    };
    let label = egui::Label::new(RichText::new(slot.title()).strong().color(color))
        .selectable(false)
        .sense(Sense::click());
    let response = ui.add(label);
    if active {
        ui.add_space(4.0);
        let glyph = if sort.desc {
            Glyph::SortDesc
        } else {
            Glyph::SortAsc
        };
        icons::show(ui, glyph, 12.0, color);
    }
    let Some(col) = slot.sort() else {
        return;
    };
    if widgets::pointer(response).clicked() {
        if active {
            sort.desc = !sort.desc;
        } else {
            *sort = SortKey {
                col,
                desc: col == Col::Exposure,
            };
        }
    }
}

fn cell(ui: &mut Ui, ctx: &NetCtx, row: &Row, slot: Slot, now: SystemTime) {
    ui.add_space(8.0);
    match slot {
        Slot::Port => {
            ui.label(RichText::new(row.port().to_string()).monospace());
        }
        Slot::Proto => {
            ui.label(row.proto_label());
        }
        Slot::Process => process_cell(ui, ctx, row),
        Slot::Bind => {
            widgets::pill(ui, row.scope().label(), scope_tone(row.scope())).on_hover_text(format!(
                "{}\n{}",
                row.bind_text(),
                row.scope().explain()
            ));
        }
        Slot::Firewall => {
            let color = theme::tone(ui, verdict_tone(&row.verdict));
            let label = egui::Label::new(RichText::new(row.verdict.label()).color(color))
                .truncate()
                .selectable(false);
            ui.add(label).on_hover_text(row.verdict.explain());
        }
        Slot::Exposure => {
            widgets::pill(ui, row.exposure().label(), exposure_tone(row.exposure()))
                .on_hover_text(row.assessment.reasons.join("\n"));
        }
        Slot::Service => {
            let text = row.known.unwrap_or("\u{2014}");
            ui.add(egui::Label::new(text).truncate().selectable(false));
        }
        Slot::First => {
            ui.label(first_text(row, now));
        }
    }
}

fn process_cell(ui: &mut Ui, ctx: &NetCtx, row: &Row) {
    ui.spacing_mut().item_spacing.x = 8.0;
    let icon = ctx.icon(row.id.owner);
    crate::brand::show_marked(ui, &row.shown, None, icon.as_deref(), 16.0);
    let hover = format!("{} \u{00b7} pid {}", row.process, row.pid);
    ui.add(egui::Label::new(&row.shown).truncate().selectable(false))
        .on_hover_text(hover);
}

/// Age of the socket; a socket already open at the start is only bounded.
pub(super) fn first_text(row: &Row, now: SystemTime) -> String {
    let age = fmt::relative(fmt::since(row.first_seen, now));
    if row.preexisting {
        format!("\u{2264} {age}")
    } else {
        age
    }
}
