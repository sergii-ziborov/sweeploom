//! Roles of a session's member processes and the memory bar by role.
//!
//! Roles are read from the command line (`sweeploom_session::process_role`).
//! A process whose line says nothing keeps the older labels: root, a detected
//! kind, or helper.

use eframe::egui::{self, Color32};
use sweeploom_core::{LiveSession, ProcessKey, ProcessSnapshot};
use sweeploom_session::{classify_process, process_role};

use super::session_lookup::ProcessIndex;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::{self, Segment};

/// One member process with its role resolved.
pub(super) struct Member<'a> {
    /// The process.
    pub process: &'a ProcessSnapshot,
    /// Role as a table cell reads it, e.g. `Renderer (site unknown)`.
    pub role: String,
    /// Group the role belongs to in the memory bar, e.g. `Renderer`.
    pub group: String,
    /// What the role means, for a hover.
    pub tip: &'static str,
}

/// Members of `session` that are still in the sample, root first as listed.
pub(super) fn members<'a>(session: &LiveSession, index: &ProcessIndex<'a>) -> Vec<Member<'a>> {
    let root = session.processes.first().copied();
    session
        .processes
        .iter()
        .filter_map(|key| index.get(*key))
        .map(|process| resolve(process, root))
        .collect()
}

fn resolve(process: &ProcessSnapshot, root: Option<ProcessKey>) -> Member<'_> {
    if let Some(role) = process_role(process) {
        return Member {
            process,
            role: role.text(),
            group: role.label().to_owned(),
            tip: role.explain(),
        };
    }
    let (label, tip) = if Some(process.key) == root {
        ("Root", "The process the session starts from.")
    } else if let Some(item) = classify_process(process) {
        (item.kind.label(), "A process of a known kind.")
    } else {
        ("Helper", "A child process of the session.")
    };
    Member {
        process,
        role: label.to_owned(),
        group: label.to_owned(),
        tip,
    }
}

/// Memory of every member that shares a role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Group {
    /// Role label.
    pub label: String,
    /// Processes in the group.
    pub count: usize,
    /// Their resident memory, summed.
    pub bytes: u64,
}

/// Colored groups before the rest fold into "Other".
const COLORED: usize = 7;

/// Groups by role, largest memory first. More than seven groups fold the
/// smallest into one `Other` group.
pub(super) fn groups(members: &[Member<'_>]) -> Vec<Group> {
    let mut found: Vec<Group> = Vec::new();
    for member in members {
        match found.iter_mut().find(|group| group.label == member.group) {
            Some(group) => {
                group.count += 1;
                group.bytes = group.bytes.saturating_add(member.process.rss_bytes);
            }
            None => found.push(Group {
                label: member.group.clone(),
                count: 1,
                bytes: member.process.rss_bytes,
            }),
        }
    }
    found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.label.cmp(&b.label)));
    if found.len() > COLORED + 1 {
        let rest = found.split_off(COLORED);
        found.push(Group {
            label: "Other".to_owned(),
            count: rest.iter().map(|group| group.count).sum(),
            bytes: rest
                .iter()
                .fold(0, |sum, group| sum.saturating_add(group.bytes)),
        });
    }
    found
}

/// Color of `label`: its place in the bar, or gray when it was folded.
pub(super) fn color(ui: &egui::Ui, groups: &[Group], label: &str) -> Color32 {
    match groups.iter().position(|group| group.label == label) {
        Some(at) if groups[at].label != "Other" => theme::series(ui, at),
        _ => theme::series_rest(ui),
    }
}

fn segments(ui: &egui::Ui, groups: &[Group]) -> Vec<Segment> {
    groups
        .iter()
        .enumerate()
        .map(|(at, group)| Segment {
            label: group.label.clone(),
            value: group.bytes as f64,
            detail: format!("{} \u{b7} {}", format_bytes(group.bytes), group.count),
            color: if group.label == "Other" {
                theme::series_rest(ui)
            } else {
                theme::series(ui, at)
            },
        })
        .collect()
}

/// "Memory by role": a caption, the bar, and a one-line legend. `compact`
/// keeps the bar and its hovers only.
pub(super) fn draw_bar(ui: &mut egui::Ui, groups: &[Group], compact: bool) {
    let segments = segments(ui, groups);
    if !compact {
        widgets::row(ui, 18.0, |ui| {
            ui.label(
                egui::RichText::new("Memory by role")
                    .size(12.5)
                    .color(theme::muted(ui)),
            );
            widgets::info_mark(
                ui,
                "Resident memory of the members, grouped by what each process does. \
                 Shared pages are counted in every process that maps them.",
            );
        });
        ui.add_space(theme::XS);
    }
    widgets::segment_bar(ui, &segments, if compact { 10.0 } else { 12.0 });
    if !compact {
        ui.add_space(theme::SM);
        widgets::legend_line(ui, &segments);
    }
}

#[cfg(test)]
#[path = "session_roles_tests.rs"]
pub(super) mod tests;
