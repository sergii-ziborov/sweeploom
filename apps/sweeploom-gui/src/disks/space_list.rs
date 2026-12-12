//! Space map: the Easy list and the right-click menu of tiles and rows. Owner: D3.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Id, Rect, RichText, Sense, UiBuilder};
use sweeploom_disks::{SpaceClass, VerdictSource};

use super::TreeCache;
use super::body::card_bg;
use super::tree::{self, EasyItem};
use crate::app::SweepLoomApp;
use crate::disks::colors;
use crate::disks::view_state::acts::Act;
use crate::theme::{self, Tone};
use crate::widgets;

/// What a right click on the map or the list pointed at.
#[derive(Clone, Debug)]
pub(super) struct MenuTarget {
    pub(super) path: PathBuf,
    pub(super) cleanup: bool,
}

/// Show in the file manager, copy the path, open Cleanup: for the tile last right-clicked.
pub(super) fn menu(ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let target = ui
        .ctx()
        .data(|data| data.get_temp::<MenuTarget>(Id::new("disks-space-menu")));
    let Some(target) = target else {
        return;
    };
    let reveal = if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Show in Explorer"
    } else {
        "Show in file manager"
    };
    if ui.button(reveal).clicked() {
        acts.push(Act::Reveal(target.path.clone()));
        ui.close();
    }
    if ui.button("Copy path").clicked() {
        acts.push(Act::CopyPath(target.path.clone()));
        ui.close();
    }
    if target.cleanup && ui.button("Open in Cleanup").clicked() {
        acts.push(Act::OpenCleanup);
        ui.close();
    }
}

fn easy_for(ctx: &egui::Context, cache: &TreeCache) -> Arc<Vec<EasyItem>> {
    let id = Id::new("disks-space-easy");
    if let Some((stamp, items)) = ctx.data(|data| data.get_temp::<(u64, Arc<Vec<EasyItem>>)>(id))
        && stamp == cache.stamp
    {
        return items;
    }
    let items = Arc::new(tree::easy_items(&cache.tree, 200));
    ctx.data_mut(|data| data.insert_temp(id, (cache.stamp, Arc::clone(&items))));
    items
}

pub(super) fn list_card(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    cache: &TreeCache,
    rect: Rect,
    acts: &mut Vec<Act>,
) {
    card_bg(ui, rect);
    let inner = rect.shrink2(egui::vec2(12.0, 10.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    let _ = app;
    let items = easy_for(child.ctx(), cache);
    child.set_clip_rect(rect.intersect(child.clip_rect()));
    widgets::row(&mut child, 22.0, |ui| {
        ui.label(RichText::new("Easy to delete").strong().size(14.0));
        let total = crate::format::format_bytes(cache.tree.totals.easy);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::caption(ui, total);
        });
    });
    if items.is_empty() {
        widgets::caption(
            &mut child,
            "Nothing here is marked easy to delete yet. Cleanup finds more.",
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("disks-easy-list")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in items.iter() {
                easy_row(ui, item, acts);
            }
        });
}

fn easy_row(ui: &mut egui::Ui, item: &EasyItem, acts: &mut Vec<Act>) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4.0, theme::inset(ui));
    }
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(4.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let dot = theme::tone(&row, Tone::Ok);
    let (mark, _) = row.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
    row.painter().circle_filled(mark.center(), 4.0, dot);
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if item.source == VerdictSource::Cleanup && widgets::link_chip(ui, "Cleanup").clicked() {
            acts.push(Act::OpenCleanup);
        }
        ui.label(RichText::new(crate::format::format_bytes(item.bytes)).color(theme::muted(ui)));
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(&item.name).truncate());
        });
    });
    let (path, cleanup) = (item.path.clone(), item.source == VerdictSource::Cleanup);
    response.clone().on_hover_ui(|ui| {
        ui.set_max_width(340.0);
        ui.label(RichText::new(crate::format::short_path(&path)).strong());
        colors::class_pill(ui, &SpaceClass::Easy);
        ui.label(&item.reason);
    });
    if response.secondary_clicked() {
        let target = MenuTarget { path, cleanup };
        ui.ctx()
            .data_mut(|data| data.insert_temp(Id::new("disks-space-menu"), target));
    }
    response.context_menu(|ui| menu(ui, acts));
}
