//! Drives tab: disks, partition bars, selection and actions. Owner: D3.
//!
//! The page is a toolbar, the list of disk cards (the one block that scrolls, and only with many
//! disks) and the detail card of the selection. Looking never writes: the buttons only ask the
//! operation dialog to open, and the dialog re-checks everything.

use eframe::egui::{self, Align, Key, Layout, Modifiers};
use sweeploom_disks::{DiskSnapshot, Platform};

use crate::app::SweepLoomApp;
use crate::disks::view_state::acts::{self, Act};
use crate::disks::{Selection, dialog_open};
use crate::theme;
use crate::widgets::{self, fit};

#[path = "detail_actions.rs"]
mod actions;
#[path = "drives_card.rs"]
mod card;
#[path = "detail.rs"]
mod detail;
#[path = "drives_parts.rs"]
mod parts;
#[cfg(test)]
pub(super) use actions::{actions_for, blocked};

pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    #[cfg(debug_assertions)]
    for op in std::mem::take(&mut app.disks.ui.shot) {
        op.apply(app);
    }
    let selection = effective_selection(app);
    let mut acts = Vec::new();
    draw(app, ui, selection.as_ref(), &mut acts);
    keys(app, ui.ctx(), selection.as_ref(), &mut acts);
    acts::apply(app, ui.ctx(), acts);
}

/// The selection to draw: the user's while it still exists (a gone one is dropped), else the
/// Windows volume. Drawing never stores the default, so a screen nobody touched stays unselected.
fn effective_selection(app: &mut SweepLoomApp) -> Option<Selection> {
    let snapshot = app.disks.data.snapshot()?;
    let current = app.disks.selection.clone();
    let found = current
        .as_ref()
        .is_some_and(|selection| actions::resolve(snapshot, selection).is_some());
    if found {
        return current;
    }
    let next = first_selection(snapshot);
    app.disks.selection = None;
    next
}

pub(super) fn first_selection(snapshot: &DiskSnapshot) -> Option<Selection> {
    let boot = snapshot.host.boot_volume.as_ref();
    for disk in &snapshot.disks {
        for part in &disk.partitions {
            if part.volume.as_ref().map(|v| &v.id) == boot && boot.is_some() {
                return parts::selection_for(disk, part.extent);
            }
        }
    }
    let disk = snapshot.disks.first()?;
    let part = disk.partitions.first()?;
    parts::selection_for(disk, part.extent)
}

fn draw(app: &SweepLoomApp, ui: &mut egui::Ui, selected: Option<&Selection>, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let tier = fit::page_tier(ui.ctx());
    toolbar(ui, (app, selected), tier, acts);
    ui.add_space(theme::SM);
    let reserve = detail::detail_height(tier) + theme::SM;
    fit::trailing(ui, reserve, |ui, _| list(ui, app, (tier, selected), acts));
    ui.add_space(theme::SM);
    detail::show(ui, app, tier, selected, acts);
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The disk "Analyze as admin" reads: the selected one, else the system disk, else the first.
fn analyze_target(
    selected: Option<&Selection>,
    snapshot: &DiskSnapshot,
) -> Option<sweeploom_disks::DiskId> {
    let picked = selected.map(|s| s.disk().unique.clone());
    let pick = |unique: &str| snapshot.disks.iter().find(|d| d.id.unique == unique);
    picked
        .as_deref()
        .and_then(pick)
        .or_else(|| snapshot.disks.iter().find(|d| d.system_disk))
        .or_else(|| snapshot.disks.first())
        .map(|disk| disk.id.clone())
}

fn toolbar(
    ui: &mut egui::Ui,
    (app, selected): (&SweepLoomApp, Option<&Selection>),
    tier: fit::Tier,
    acts: &mut Vec<Act>,
) {
    widgets::row(ui, 32.0, |ui| {
        if widgets::button(ui, "Refresh", true).clicked() {
            acts.push(Act::Refresh);
        }
        let Some(snapshot) = app.disks.data.snapshot() else {
            widgets::caption(ui, "Reading disks\u{2026}");
            return;
        };
        let total: u64 = snapshot.disks.iter().map(|disk| disk.size).sum();
        let mut text = format!(
            "{} {} \u{b7} {} \u{b7} read {}",
            snapshot.disks.len(),
            if snapshot.disks.len() == 1 {
                "disk"
            } else {
                "disks"
            },
            crate::format::format_bytes(total),
            crate::format::ago(now_ms(), snapshot.taken_ms)
        );
        if let Some(job) = app.disks.data.job() {
            text.push_str(&format!(" \u{b7} {} {}/{}", job.label, job.done, job.total));
        }
        widgets::caption(ui, text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            admin(ui, (app, selected), snapshot, tier, acts);
        });
    });
}

/// The admin pill and the button that asks for the one UAC prompt.
fn admin(
    ui: &mut egui::Ui,
    (app, selected): (&SweepLoomApp, Option<&Selection>),
    snapshot: &DiskSnapshot,
    tier: fit::Tier,
    acts: &mut Vec<Act>,
) {
    let windows = snapshot.host.platform == Platform::Windows;
    if !windows || crate::disks::view_state::store(app) {
        return;
    }
    if snapshot.elevated {
        widgets::pill(ui, "Admin", theme::Tone::Ok);
        return;
    }
    if let Some(target) = analyze_target(selected, snapshot) {
        let analyzed = app.disks.data.analysis(&target).is_some();
        let label = if analyzed {
            "Analyze again"
        } else {
            "Analyze as admin"
        };
        let response = widgets::button(ui, label, true).on_hover_text(
            "One Windows permission prompt, then exact resize limits, used and free maps, \
             SMART counters and BitLocker status for this disk.",
        );
        if response.clicked() {
            acts.push(Act::Analyze(target));
        }
        if analyzed {
            widgets::pill(ui, "Analyzed", theme::Tone::Ok);
            return;
        }
    }
    let why = "Not admin: some details are hidden. Analyze as admin reads them.";
    if tier == fit::Tier::Tight {
        widgets::info_mark(ui, why);
    } else {
        widgets::pill(
            ui,
            "Not admin \u{b7} some details hidden",
            theme::Tone::Muted,
        )
        .on_hover_text(why);
    }
}

fn list(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    (tier, selected): (fit::Tier, Option<&Selection>),
    acts: &mut Vec<Act>,
) {
    if let Some(error) = app.disks.data.error() {
        ui.horizontal(|ui| {
            widgets::caption(ui, error);
            if widgets::button(ui, "Retry", true).clicked() {
                acts.push(Act::Refresh);
            }
        });
    }
    let Some(snapshot) = app.disks.data.snapshot() else {
        return;
    };
    if snapshot.disks.is_empty() {
        widgets::caption(ui, "No disks found.");
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("disks-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = theme::SM;
            for disk in &snapshot.disks {
                card::disk_card(ui, app, disk, tier, selected, acts);
            }
            for note in &snapshot.notes {
                widgets::caption(ui, note);
            }
        });
}

/// Arrow keys move the selection, Enter opens the Space map, F5 reads again.
fn keys(app: &SweepLoomApp, ctx: &egui::Context, current: Option<&Selection>, acts: &mut Vec<Act>) {
    if dialog_open(app) || ctx.memory(|memory| memory.focused().is_some()) {
        return;
    }
    let pressed = |key: Key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    if pressed(Key::F5) {
        acts.push(Act::Refresh);
    }
    let (dx, dy) = (
        i32::from(pressed(Key::ArrowRight)) - i32::from(pressed(Key::ArrowLeft)),
        i32::from(pressed(Key::ArrowDown)) - i32::from(pressed(Key::ArrowUp)),
    );
    let (Some(snapshot), Some(current)) = (app.disks.data.snapshot(), current) else {
        return;
    };
    if dx != 0 || dy != 0 {
        acts.push(Act::Select(Some(step(snapshot, current, dx, dy))));
    }
    if pressed(Key::Enter)
        && let Some(id) = volume_of(snapshot, current)
    {
        acts.push(Act::SpaceFor(id));
    }
}

fn volume_of(snapshot: &DiskSnapshot, selection: &Selection) -> Option<sweeploom_disks::VolumeId> {
    let Selection::Partition { disk, extent } = selection else {
        return None;
    };
    let disk = snapshot.disks.iter().find(|d| d.id.unique == disk.unique)?;
    let part = disk.partitions.iter().find(|part| part.extent == *extent)?;
    Some(part.volume.as_ref()?.id.clone())
}

/// The selection after an arrow key: left and right along the disk's bar, up and down across
/// disks at the same position. Stays put at the ends.
pub(super) fn step(snapshot: &DiskSnapshot, current: &Selection, dx: i32, dy: i32) -> Selection {
    let rows: Vec<Vec<Selection>> = snapshot
        .disks
        .iter()
        .map(|disk| {
            parts::parts_of(disk)
                .iter()
                .filter_map(|part| parts::selection_for(disk, part.extent))
                .collect()
        })
        .collect();
    let found = rows.iter().enumerate().find_map(|(row, items)| {
        let col = items.iter().position(|item| item == current)?;
        Some((row, col))
    });
    let Some((row, col)) = found else {
        return current.clone();
    };
    let row = (row as i32 + dy).clamp(0, rows.len() as i32 - 1) as usize;
    let col = if dy == 0 { col as i32 + dx } else { col as i32 };
    let col = col.clamp(0, rows[row].len() as i32 - 1);
    rows[row]
        .get(col as usize)
        .cloned()
        .unwrap_or_else(|| current.clone())
}
