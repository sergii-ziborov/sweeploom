//! Member table of a session: icon, name, PID, role, memory bar, CPU and start.
//! A row opens the process in the Inspector. Columns sort.

use std::collections::HashSet;

use eframe::egui::{self, RichText};
use egui_extras::{Column, TableRow};
use sweeploom_core::{ProcessKey, ProcessSafetyClass, ProcessSnapshot};

use super::session_roles::{self, Group, Member};
use crate::format::format_bytes;
use crate::sort::{Col, Sort, header_cell};
use crate::widgets;

/// Everything the table needs from its caller.
pub(super) struct Input<'a> {
    /// Session id, to keep column widths per session.
    pub session_id: u64,
    /// Rows, in no particular order.
    pub members: &'a [Member<'a>],
    /// Role groups, for the colors beside each role.
    pub groups: &'a [Group],
    /// Whole sample, to find a process icon through its parents.
    pub all: &'a [ProcessSnapshot],
    /// Space under the table that the caller keeps for itself.
    pub reserve: f32,
    /// A past moment is shown: the helper checkboxes cannot select.
    pub locked: bool,
}

fn sort_id() -> egui::Id {
    egui::Id::new("session-members-sort")
}

/// Indices of `members` in the order `sort` asks for.
pub(super) fn order(members: &[Member<'_>], sort: Sort) -> Vec<usize> {
    let mut index: Vec<usize> = (0..members.len()).collect();
    index.sort_by(|&left, &right| {
        let (a, b) = (&members[left], &members[right]);
        let by = match sort.col {
            Col::Name => title(a.process)
                .to_lowercase()
                .cmp(&title(b.process).to_lowercase()),
            Col::Pid => a.process.pid.cmp(&b.process.pid),
            Col::Status => a.role.to_lowercase().cmp(&b.role.to_lowercase()),
            Col::Cpu => a.process.cpu_percent.total_cmp(&b.process.cpu_percent),
            Col::Started => a.process.started_at.cmp(&b.process.started_at),
            _ => a.process.rss_bytes.cmp(&b.process.rss_bytes),
        };
        let by = if sort.desc { by.reverse() } else { by };
        by.then_with(|| a.process.pid.cmp(&b.process.pid))
    });
    index
}

/// Name a row shows: the Node workload when there is one, else the process name.
fn title(process: &ProcessSnapshot) -> String {
    sweeploom_session::node_identity(process)
        .map(|id| format!("Node \u{b7} {}", id.workload))
        .unwrap_or_else(|| process.name.clone())
}

/// Draw the table. `selected` adds a checkbox column. The member whose row was
/// clicked goes to `clicked`.
pub(super) fn draw(
    ui: &mut egui::Ui,
    input: &Input<'_>,
    mut selected: Option<&mut HashSet<ProcessKey>>,
    clicked: &mut Option<ProcessKey>,
) {
    let mut sort = ui
        .data(|data| data.get_temp::<Sort>(sort_id()))
        .unwrap_or(Sort::size_desc());
    let rows = order(input.members, sort);
    let most = input
        .members
        .iter()
        .map(|member| member.process.rss_bytes)
        .max()
        .unwrap_or(0);
    let checks = selected.is_some();
    widgets::fit::trailing(ui, input.reserve, |ui, height| {
        ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
        let id = format!("session-members-{}-{checks}", input.session_id);
        let table = widgets::table(ui, &id)
            .min_scrolled_height(height)
            .max_scroll_height(height)
            .striped(true)
            .resizable(false)
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center));
        let table = columns(table, checks);
        table
            .header(30.0, |mut header| headers(&mut header, &mut sort, checks))
            .body(|body| {
                body.rows(widgets::TABLE_ROW, rows.len(), |mut row| {
                    let Some(member) = rows.get(row.index()).map(|&at| &input.members[at]) else {
                        return;
                    };
                    fill_row(
                        &mut row,
                        input,
                        member,
                        most,
                        selected.as_deref_mut(),
                        clicked,
                    );
                });
            });
    });
    ui.data_mut(|data| data.insert_temp(sort_id(), sort));
}

fn columns(table: egui_extras::TableBuilder<'_>, checks: bool) -> egui_extras::TableBuilder<'_> {
    let table = if checks {
        table.column(Column::exact(22.0))
    } else {
        table
    };
    table
        .column(Column::initial(150.0).at_least(100.0).clip(true))
        .column(Column::initial(54.0).at_least(44.0).clip(true))
        .column(Column::remainder().at_least(120.0).clip(true))
        .column(Column::initial(120.0).at_least(84.0).clip(true))
        .column(Column::initial(58.0).at_least(44.0).clip(true))
        .column(Column::initial(84.0).at_least(60.0).clip(true))
}

fn headers(header: &mut TableRow<'_, '_>, sort: &mut Sort, checks: bool) {
    if checks {
        header.col(|_| {});
    }
    header.col(|ui| header_cell(ui, sort, Col::Name, "Process"));
    header.col(|ui| header_cell(ui, sort, Col::Pid, "PID"));
    header.col(|ui| header_cell(ui, sort, Col::Status, "Role"));
    header.col(|ui| header_cell(ui, sort, Col::Size, "Memory"));
    header.col(|ui| header_cell(ui, sort, Col::Cpu, "CPU"));
    header.col(|ui| header_cell(ui, sort, Col::Started, "Started"));
}

fn fill_row(
    row: &mut TableRow<'_, '_>,
    input: &Input<'_>,
    member: &Member<'_>,
    most: u64,
    selected: Option<&mut HashSet<ProcessKey>>,
    clicked: &mut Option<ProcessKey>,
) {
    let process = member.process;
    let mut box_rect = None;
    if let Some(selected) = selected {
        row.col(|ui| {
            let blocked = process.safety_class == ProcessSafetyClass::SystemCritical;
            let mut on = selected.contains(&process.key);
            let response = widgets::check_enabled(ui, &mut on, !blocked && !input.locked);
            box_rect = Some(response.rect);
            if input.locked {
                response.clone().on_hover_text("Back to live to select");
            }
            if response.changed() {
                if on {
                    selected.insert(process.key);
                } else {
                    selected.remove(&process.key);
                }
            }
        });
    }
    row.col(|ui| name_cell(ui, input, member));
    row.col(|ui| {
        ui.add(egui::Label::new(process.pid.to_string()).selectable(false));
    });
    row.col(|ui| role_cell(ui, input, member));
    row.col(|ui| memory_cell(ui, input, member, most));
    row.col(|ui| cpu_cell(ui, process.cpu_percent));
    row.col(|ui| {
        let text = format!("{} ago", super::session_label::duration(process.runtime));
        ui.add(egui::Label::new(text).truncate().selectable(false));
    });
    let response = row.response();
    let on_box = box_rect.is_some_and(|rect| {
        response
            .ctx
            .input(|input| input.pointer.interact_pos())
            .is_some_and(|at| rect.contains(at))
    });
    if response.clicked() && !on_box {
        *clicked = Some(process.key);
    }
}

fn name_cell(ui: &mut egui::Ui, input: &Input<'_>, member: &Member<'_>) {
    let process = member.process;
    ui.spacing_mut().item_spacing.x = 8.0;
    let icon = crate::icon_path::for_process(process, input.all);
    crate::brand::show_marked(ui, &process.name, None, icon.as_deref(), 18.0);
    let text = RichText::new(title(process)).strong();
    ui.add(egui::Label::new(text).truncate().selectable(false))
        .on_hover_text(process_tip(process));
}

fn role_cell(ui: &mut egui::Ui, input: &Input<'_>, member: &Member<'_>) {
    ui.spacing_mut().item_spacing.x = 6.0;
    let color = session_roles::color(ui, input.groups, &member.group);
    let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(dot.center(), 4.0, color);
    ui.add(egui::Label::new(&member.role).truncate().selectable(false))
        .on_hover_text(member.tip);
}

fn memory_cell(ui: &mut egui::Ui, input: &Input<'_>, member: &Member<'_>, most: u64) {
    ui.spacing_mut().item_spacing.x = 6.0;
    let rss = member.process.rss_bytes;
    let color = session_roles::color(ui, input.groups, &member.group);
    widgets::meter(ui, rss as f32 / most.max(1) as f32, color, 36.0, 8.0);
    let total: u64 = input
        .members
        .iter()
        .fold(0, |sum, item| sum.saturating_add(item.process.rss_bytes));
    ui.add(
        egui::Label::new(format_bytes(rss))
            .truncate()
            .selectable(false),
    )
    .on_hover_text(format!(
        "{:.0}% of the session's memory. Shared pages are counted in each process.",
        100.0 * rss as f64 / total.max(1) as f64
    ));
}

fn cpu_cell(ui: &mut egui::Ui, cpu: f32) {
    let cores = widgets::logical_cores(ui.ctx());
    let text = crate::format::cpu_percent_label(cpu, cores);
    let rich = if crate::format::cpu_is_hot(cpu, cores) {
        RichText::new(text).color(crate::theme::tone(ui, crate::theme::Tone::Warn))
    } else {
        RichText::new(text)
    };
    ui.add(egui::Label::new(rich).selectable(false))
        .on_hover_text(crate::format::cpu_hover(cpu, cores));
}

/// Hover of the name: parent, script, executable, folder and command line.
fn process_tip(process: &ProcessSnapshot) -> String {
    let parent = process
        .parent
        .map_or_else(|| "?".to_owned(), |key| key.pid.to_string());
    let mut lines = vec![format!(
        "PID {} \u{b7} parent {parent} \u{b7} up {}",
        process.pid,
        super::session_label::duration(process.runtime)
    )];
    if let Some(script) = sweeploom_session::node_identity(process).and_then(|id| id.entrypoint) {
        lines.push(format!("Script: {}", crate::format::short_path(&script)));
    }
    if let Some(exe) = &process.exe {
        lines.push(format!("Executable: {}", crate::format::short_path(exe)));
    }
    if let Some(cwd) = &process.cwd {
        lines.push(format!(
            "Working directory: {}",
            crate::format::short_path(cwd)
        ));
    }
    let command = process.command.join(" ");
    if !command.is_empty() {
        let shown: String = command.chars().take(400).collect();
        lines.push(format!("Command: {shown}"));
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "session_members_tests.rs"]
mod tests;
