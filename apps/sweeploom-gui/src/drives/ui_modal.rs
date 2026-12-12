//! The shell of every Drive Sync dialog, and the confirmation for adding a drive (B.7).

use eframe::egui::{self, Align, Frame, Layout, RichText, Vec2, vec2};

use super::ui_tab::{Act, Flow};
use super::worker::VolumeChoice;
use crate::theme;
use crate::widgets;

/// Height of a modal's header.
const HEAD: f32 = 48.0;
/// Height of a modal's footer.
const FOOT: f32 = 48.0;

/// Where the last modal left how far its content ran past its area (tests read it).
pub(super) const OVER_ID: &str = "sync-modal-over";

/// A modal that fits the window: `want`, but never larger than the window less 16.
pub(super) fn fit(ctx: &egui::Context, want: Vec2) -> Vec2 {
    let screen = ctx.content_rect().size();
    vec2(want.x.min(screen.x - 16.0), want.y.min(screen.y - 16.0))
}

/// Draw a modal card with a title and a close button. `body` gets the area below the header and
/// its size. True when the user closed it (close button, Esc or a click outside).
pub(super) fn modal(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    want: Vec2,
    body: impl FnOnce(&mut egui::Ui, Vec2),
) -> bool {
    let size = fit(ctx, want);
    let shown = egui::Modal::new(egui::Id::new(id))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui)
                .show(ui, |ui| {
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let closed = header(ui, title, size.x);
                    let inner = vec2(size.x, size.y - HEAD);
                    ui.allocate_ui_with_layout(inner, Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(inner);
                        ui.set_max_size(inner);
                        body(ui, inner);
                    });
                    closed
                })
                .inner
        });
    shown.inner || shown.should_close()
}

fn header(ui: &mut egui::Ui, title: &str, width: f32) -> bool {
    let (top, _) = ui.allocate_exact_size(vec2(width, HEAD), egui::Sense::hover());
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(top.shrink2(vec2(16.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    let closed = crate::inspect::close_button(&mut row).clicked();
    row.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(title).size(16.0).strong()).truncate());
    });
    crate::inspect::hairline(ui, top);
    closed
}

/// Content above a footer row. `content` gets the padded area; `footer` gets a right-to-left row.
pub(super) fn sections(
    ui: &mut egui::Ui,
    size: Vec2,
    content: impl FnOnce(&mut egui::Ui),
    footer: impl FnOnce(&mut egui::Ui),
) {
    let (area, _) = ui.allocate_exact_size(vec2(size.x, size.y - FOOT), egui::Sense::hover());
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area.shrink2(vec2(16.0, 10.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    inner.set_clip_rect(area.intersect(ui.clip_rect()));
    inner.spacing_mut().item_spacing = vec2(8.0, 4.0);
    content(&mut inner);
    let over = (inner.min_rect().bottom() - (area.bottom() - 10.0)).max(0.0);
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new(OVER_ID), over));
    let (bar, _) = ui.allocate_exact_size(vec2(size.x, FOOT), egui::Sense::hover());
    let rule = egui::Rect::from_min_max(bar.min, egui::pos2(bar.right(), bar.top() + 1.0));
    crate::inspect::hairline(ui, rule);
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(vec2(16.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    footer(&mut row);
}

/// Confirm adding a drive.
pub(crate) struct AddDrive {
    pub(super) volume: VolumeChoice,
    pub(super) key_only: bool,
}

impl AddDrive {
    /// Ask about `volume`.
    pub(super) fn new(volume: VolumeChoice) -> Self {
        Self {
            volume,
            key_only: false,
        }
    }
}

/// The confirmation: a hidden folder is created, unless the drive is only a key.
pub(super) fn add(ctx: &egui::Context, add: &mut AddDrive) -> Flow {
    let name = if add.volume.label.is_empty() {
        "this drive".to_owned()
    } else {
        add.volume.label.clone()
    };
    let (mut go, mut cancel) = (false, false);
    let closed = modal(
        ctx,
        "drive-sync-add",
        "Add a drive",
        vec2(460.0, 250.0),
        |ui, size| {
            sections(
                ui,
                size,
                |ui| add_body(ui, add, &name),
                |ui| {
                    go = widgets::primary_button(ui, "Add drive").clicked();
                    cancel = widgets::button(ui, "Cancel", true).clicked();
                },
            );
        },
    );
    if go {
        Flow::Do(Act::AddDrive(add.volume.clone(), add.key_only))
    } else if closed || cancel {
        Flow::Close
    } else {
        Flow::Open
    }
}

fn add_body(ui: &mut egui::Ui, add: &mut AddDrive, name: &str) {
    let letter = add
        .volume
        .letter
        .map(|c| format!(" ({c}:)"))
        .unwrap_or_default();
    ui.add(
        egui::Label::new(
            RichText::new(format!(
                "SweepLoom will create a hidden .sweeploom-sync folder on {name}{letter}."
            ))
            .size(13.5),
        )
        .wrap(),
    );
    widgets::caption(
        ui,
        "It holds a marker that lets SweepLoom recognize the drive on any PC, and the record of what was copied.",
    );
    ui.add_space(theme::SM);
    widgets::check_label(
        ui,
        &mut add.key_only,
        "Use only as a key, don't write to it",
    );
    widgets::caption(
        ui,
        "A key drive can lock this PC when it is removed, but it cannot hold synced folders. It is recognized by its serial number only.",
    );
}
