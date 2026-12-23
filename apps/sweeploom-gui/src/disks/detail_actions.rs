//! Drives tab: the actions of a selection, with the reason when one is blocked. Owner: D3.
//!
//! Every action is shown. One the safety table blocks is disabled with every failing rule as
//! its tooltip, so people learn why instead of wondering where the button went.

use eframe::egui::{self, Align, Layout};
use sweeploom_disks::{Allow, Disk, DiskSnapshot, OpClass, Platform, Spot, safety};

use crate::app::SweepLoomApp;
use crate::disks::Selection;
use crate::disks::view_state::acts::Act;
use crate::disks::view_state::store;
use crate::widgets::{self, fit::Tier};

/// One button: its words and the operations it can start, first allowed one wins.
#[derive(Clone, Copy)]
pub(in crate::disks) struct Action {
    pub label: &'static str,
    pub classes: &'static [OpClass],
    pub danger: bool,
}

const fn action(label: &'static str, classes: &'static [OpClass], danger: bool) -> Action {
    Action {
        label,
        classes,
        danger,
    }
}

const CHECK: Action = action("Check", &[OpClass::Check], false);
const OPTIMIZE: Action = action("Optimize", &[OpClass::Optimize], false);
const RESIZE: Action = action("Resize\u{2026}", &[OpClass::Shrink, OpClass::Extend], false);
const LETTER: Action = action(
    "Letter & label\u{2026}",
    &[OpClass::Letter, OpClass::Label],
    false,
);
const FORMAT: Action = action("Format\u{2026}", &[OpClass::Format], true);
const DELETE: Action = action("Delete\u{2026}", &[OpClass::Delete], true);
const NEW_VOLUME: Action = action("New volume\u{2026}", &[OpClass::NewVolume], false);
const CLONE: Action = action("Clone disk\u{2026}", &[OpClass::Clone], true);

/// The place a selection points at, looked up in `snapshot`.
pub(super) fn resolve<'a>(snapshot: &'a DiskSnapshot, selection: &Selection) -> Option<Spot<'a>> {
    let disk = sweeploom_disks::plan::find_disk(&snapshot.disks, selection.disk())?;
    match selection {
        Selection::Disk(_) => Some(Spot::Disk(disk)),
        Selection::Partition { extent, .. } => disk
            .partitions
            .iter()
            .find(|part| part.extent == *extent)
            .map(|part| Spot::Partition(disk, part)),
        Selection::Free { extent, .. } => disk
            .free
            .contains(extent)
            .then_some(Spot::Free(disk, *extent)),
    }
}

/// Why none of `classes` can run on `spot`: every failing rule, one per line. `None` when one can.
pub(in crate::disks) fn blocked(
    app: &SweepLoomApp,
    disk: &Disk,
    classes: &[OpClass],
    spot: &Spot<'_>,
) -> Option<String> {
    let snapshot = app.disks.data.snapshot()?;
    let analysis = app.disks.data.analysis(&disk.id);
    let mut lines: Vec<String> = Vec::new();
    for &class in classes {
        match safety::allowed(class, spot, &snapshot.host, analysis) {
            Allow::No(block) => lines.push(block.text),
            _ => return None,
        }
        let failing = safety::checks(class, spot, &snapshot.host)
            .into_iter()
            .filter(|check| !check.ok)
            .map(|check| check.text);
        lines.extend(failing);
    }
    let mut seen = std::collections::HashSet::new();
    lines.retain(|line| seen.insert(line.clone()));
    Some(lines.join("\n"))
}

/// The first operation of `action` the safety table allows; the first one when none is.
fn first_allowed(app: &SweepLoomApp, disk: &Disk, action: &Action, spot: &Spot<'_>) -> OpClass {
    let host = app.disks.data.snapshot().map(|snapshot| &snapshot.host);
    let analysis = app.disks.data.analysis(&disk.id);
    let open = |class: OpClass| {
        host.is_some_and(|host| {
            !matches!(safety::allowed(class, spot, host, analysis), Allow::No(_))
        })
    };
    let found = action.classes.iter().copied().find(|&class| open(class));
    found.unwrap_or(action.classes[0])
}

/// The actions that make sense for a spot, in button order.
pub(in crate::disks) fn actions_for(spot: &Spot<'_>) -> &'static [Action] {
    match spot {
        Spot::Partition(..) => &[CHECK, OPTIMIZE, RESIZE, LETTER, FORMAT, DELETE],
        Spot::Free(..) => &[NEW_VOLUME],
        Spot::Disk(_) => &[CLONE],
    }
}

/// Draw one button; a click asks for the first operation of `action` that is allowed.
fn button(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    disk: &Disk,
    selection: &Selection,
    spot: &Spot<'_>,
    action: &Action,
    acts: &mut Vec<Act>,
) {
    let why = blocked(app, disk, action.classes, spot);
    let enabled = why.is_none();
    let response = if action.danger {
        widgets::danger_button(ui, action.label, enabled)
    } else {
        widgets::button(ui, action.label, enabled)
    };
    let response = match &why {
        Some(text) => response.on_disabled_hover_text(text),
        None => response,
    };
    if enabled && response.clicked() {
        let class = first_allowed(app, disk, action, spot);
        acts.push(Act::Select(Some(selection.clone())));
        acts.push(Act::Open(class, selection.clone()));
    }
}

/// The right-click menu of a bar segment: the same actions as the buttons.
pub(super) fn menu(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    disk: &Disk,
    selection: &Selection,
    acts: &mut Vec<Act>,
) {
    let Some(snapshot) = app.disks.data.snapshot() else {
        return;
    };
    let Some(spot) = resolve(snapshot, selection) else {
        return;
    };
    if snapshot.host.platform != Platform::Windows || store(app) {
        ui.label("Changing partitions is Windows-only in this version.");
        return;
    }
    for item in actions_for(&spot) {
        let why = blocked(app, disk, item.classes, &spot);
        let response = ui.add_enabled(why.is_none(), egui::Button::new(item.label));
        let response = match &why {
            Some(text) => response.on_disabled_hover_text(text),
            None => response,
        };
        if response.clicked() {
            let class = first_allowed(app, disk, item, &spot);
            acts.push(Act::Select(Some(selection.clone())));
            acts.push(Act::Open(class, selection.clone()));
            ui.close();
        }
    }
}

/// The button row of the detail card: every action, `More` on a short page, the Space map link.
pub(super) fn buttons(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    tier: Tier,
    selection: &Selection,
    spot: &Spot<'_>,
    acts: &mut Vec<Act>,
) {
    let Some(snapshot) = app.disks.data.snapshot() else {
        return;
    };
    let disk = match spot {
        Spot::Disk(disk) | Spot::Free(disk, _) | Spot::Partition(disk, _) => *disk,
    };
    if store(app) {
        crate::edition::full_only_note(ui, "Partition changes");
        return;
    }
    if snapshot.host.platform != Platform::Windows {
        widgets::caption(ui, "Changing partitions is Windows-only in this version.");
        return;
    }
    ui.horizontal(|ui| {
        let list = actions_for(spot);
        let shown = if tier == Tier::Tight && list.len() > 3 {
            3
        } else {
            list.len()
        };
        for item in &list[..shown] {
            button(ui, app, disk, selection, spot, item, acts);
        }
        if shown < list.len() {
            ui.menu_button("More", |ui| menu(ui, app, disk, selection, acts));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Spot::Partition(_, part) = spot
                && let Some(volume) = &part.volume
                && widgets::link_chip(ui, "Space map").clicked()
            {
                acts.push(Act::SpaceFor(volume.id.clone()));
            }
        });
    });
}
