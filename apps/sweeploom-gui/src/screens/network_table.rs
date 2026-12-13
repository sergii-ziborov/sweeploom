//! Process table of the Network screen: one flexible remote column, icons, full height.

use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_core::ProcessKey;

use crate::format::{cpu_percent_label, format_bytes};
use crate::sort::{Col, Sort, header_cell};
use crate::widgets::{self, two_line};
use eframe::egui::{self, RichText};
use egui_extras::Column;

use super::Row;

#[derive(Clone)]
struct Cache {
    at: SystemTime,
    n: usize,
    bytes: bool,
    rows: Arc<Vec<Row>>,
}

pub(super) fn cached(ui: &egui::Ui, at: SystemTime, n: usize) -> Option<(bool, Arc<Vec<Row>>)> {
    let hit = ui.ctx().data(|data| data.get_temp::<Cache>(cache_id()))?;
    (hit.at == at && hit.n == n).then_some((hit.bytes, hit.rows))
}

pub(super) fn store(ui: &egui::Ui, at: SystemTime, n: usize, bytes: bool, rows: Arc<Vec<Row>>) {
    ui.ctx().data_mut(|data| {
        data.insert_temp(cache_id(), Cache { at, n, bytes, rows });
    });
}

fn cache_id() -> egui::Id {
    egui::Id::new("sweeploom-network-rows")
}

/// Narrowest table that still shows the Down and Up columns.
const BYTES_MIN_WIDTH: f32 = 760.0;
/// Width from which the columns start at their roomy widths.
const WIDE: f32 = 900.0;

/// Draw the process table over the whole page. Returns the process a click or
/// Enter asked to open. `keys` turns the arrow keys on.
pub(super) fn draw(
    ui: &mut egui::Ui,
    rows: &[Row],
    sort: &mut Sort,
    picked: &mut Option<ProcessKey>,
    bytes: bool,
    keys: bool,
) -> Option<ProcessKey> {
    let order = order(rows, *sort);
    // Down and Up need room: the smallest window shows the identifying columns only.
    let bytes = bytes && ui.available_width() >= BYTES_MIN_WIDTH;
    let mut opened = None;
    let scroll_to = if keys {
        keyboard(ui, rows, &order, picked, &mut opened)
    } else {
        None
    };
    widgets::fit::trailing(ui, 0.0, |ui, height| {
        ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
        // Column widths are remembered per table id: a wide and a narrow window each keep their own.
        let wide = ui.available_width() >= WIDE;
        let id = if wide {
            "network-grid-v4"
        } else {
            "network-grid-v4-narrow"
        };
        let mut table = columns(widgets::table(ui, id), bytes, height, wide)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center));
        if let Some(row) = scroll_to {
            table = table.scroll_to_row(row, None);
        }
        let scrolled = table
            .header(30.0, |mut header| headers(&mut header, sort, bytes))
            .body(|body| {
                body.rows(widgets::TABLE_ROW_TALL, rows.len(), |mut row| {
                    let Some(item) = order.get(row.index()).and_then(|&index| rows.get(index))
                    else {
                        return;
                    };
                    fill_row(&mut row, item, picked, bytes, &mut opened);
                });
            });
        crate::file_icon::note_motion(ui, scrolled.state.offset, scrolled.state.velocity());
    });
    opened
}

/// Arrow keys, PageUp/Down, Home and End move the cursor; Enter opens it.
fn keyboard(
    ui: &egui::Ui,
    rows: &[Row],
    order: &[usize],
    picked: &mut Option<ProcessKey>,
    opened: &mut Option<ProcessKey>,
) -> Option<usize> {
    let last = order.len().checked_sub(1)?;
    let at = picked.and_then(|key| order.iter().position(|&index| rows[index].key == key));
    let pressed =
        |key: egui::Key| ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    let target = if pressed(egui::Key::ArrowDown) {
        Some(at.map_or(0, |at| (at + 1).min(last)))
    } else if pressed(egui::Key::ArrowUp) {
        Some(at.map_or(last, |at| at.saturating_sub(1)))
    } else if pressed(egui::Key::PageDown) {
        Some(at.map_or(0, |at| (at + 8).min(last)))
    } else if pressed(egui::Key::PageUp) {
        Some(at.map_or(0, |at| at.saturating_sub(8)))
    } else if pressed(egui::Key::Home) {
        Some(0)
    } else if pressed(egui::Key::End) {
        Some(last)
    } else {
        None
    };
    if let Some(row) = target {
        *picked = Some(rows[order[row]].key);
    }
    if pressed(egui::Key::Enter) {
        *opened = *picked;
    }
    target
}

fn columns(
    table: egui_extras::TableBuilder<'_>,
    bytes: bool,
    height: f32,
    wide: bool,
) -> egui_extras::TableBuilder<'_> {
    // Initial widths do not shrink with the window, so a narrow table starts small:
    // with the 8-point gaps they leave the remainder column about 160 at 620 points.
    let [name, from, listen, cpu, memory] = if wide {
        [220.0, 200.0, 108.0, 72.0, 132.0]
    } else {
        [130.0, 90.0, 66.0, 54.0, 80.0]
    };
    let table = table
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .column(Column::initial(name).at_least(120.0).clip(true))
        .column(Column::remainder().at_least(130.0).clip(true))
        .column(Column::initial(from).at_least(90.0).clip(true))
        .column(Column::initial(listen).at_least(56.0).clip(true));
    let table = if bytes {
        table
            .column(Column::initial(92.0).at_least(70.0).clip(true))
            .column(Column::initial(92.0).at_least(70.0).clip(true))
    } else {
        table
    };
    // Every column shrinks to its least at the smallest window (620 points).
    table
        .column(Column::initial(cpu).at_least(50.0).clip(true))
        .column(Column::initial(memory).at_least(76.0).clip(true))
}

fn order(rows: &[Row], sort: Sort) -> Vec<usize> {
    let mut index: Vec<usize> = (0..rows.len()).collect();
    index.sort_by(|&left, &right| {
        let order = match sort.col {
            Col::Name => rows[left].name.cmp(&rows[right].name),
            Col::Cpu => rows[left].cpu.total_cmp(&rows[right].cpu),
            Col::Size => rows[left].rss.cmp(&rows[right].rss),
            _ => rows[left].name.cmp(&rows[right].name),
        };
        if sort.desc { order.reverse() } else { order }
    });
    index
}

fn headers(header: &mut egui_extras::TableRow<'_, '_>, sort: &mut Sort, bytes: bool) {
    header.col(|ui| header_cell(ui, sort, Col::Name, "Process"));
    header.col(|ui| plain_header(ui, "To"));
    header.col(|ui| plain_header(ui, "From"));
    header.col(|ui| plain_header(ui, "Listen"));
    if bytes {
        header.col(|ui| plain_header(ui, "Down"));
        header.col(|ui| plain_header(ui, "Up"));
    }
    header.col(|ui| header_cell(ui, sort, Col::Cpu, "CPU"));
    header.col(|ui| header_cell(ui, sort, Col::Size, "Memory"));
}

fn plain_header(ui: &mut egui::Ui, name: &str) {
    ui.add(egui::Label::new(RichText::new(name).strong()).selectable(false));
}

fn fill_row(
    row: &mut egui_extras::TableRow<'_, '_>,
    item: &Row,
    picked: &mut Option<ProcessKey>,
    bytes: bool,
    opened: &mut Option<ProcessKey>,
) {
    row.set_selected(*picked == Some(item.key));
    row.col(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        crate::brand::show_marked(ui, &item.name, None, item.icon.as_deref(), 18.0);
        two_line(
            ui,
            RichText::new(&item.name).strong(),
            &format!("pid {}", item.pid),
        );
    });
    row.col(|ui| clipped(ui, &item.to, &item.to_full));
    row.col(|ui| clipped(ui, &item.from, &item.from_full));
    row.col(|ui| clipped(ui, &item.listen, &item.listen_full));
    if bytes {
        row.col(|ui| {
            ui.label(super::traffic(item.bytes, item.down));
        });
        row.col(|ui| {
            ui.label(super::traffic(item.bytes, item.up));
        });
    }
    row.col(|ui| cpu_cell(ui, item.cpu));
    row.col(|ui| {
        ui.label(format_bytes(item.rss));
    });
    if row.response().clicked() {
        *picked = Some(item.key);
        *opened = Some(item.key);
    }
}

fn clipped(ui: &mut egui::Ui, short: &str, full: &str) {
    ui.add(egui::Label::new(short).truncate().selectable(false))
        .on_hover_text(full);
}

fn cpu_cell(ui: &mut egui::Ui, cpu: f32) {
    let cores = widgets::logical_cores(ui.ctx());
    let text = cpu_percent_label(cpu, cores);
    let rich = if crate::format::cpu_is_hot(cpu, cores) {
        RichText::new(text).color(crate::theme::tone(ui, crate::theme::Tone::Warn))
    } else {
        RichText::new(text)
    };
    ui.add(egui::Label::new(rich).selectable(false))
        .on_hover_text(crate::format::cpu_hover(cpu, cores));
}
