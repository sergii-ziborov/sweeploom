//! The empty vault card, the empty and loading states of the list, and the one banner slot under
//! the toolbar (A.8). At most one 32-pt row shows; the most important comes first and a "2 more"
//! chip cycles through the rest.

use std::path::PathBuf;

use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};
use sweeploom_vault::Category;

use super::parts::{self, centered_card, hero, tone_line};
use super::view::Filter;
use crate::app::SweepLoomApp;
use crate::theme::{self, Tone};
use crate::widgets;

/// Banners waiting to be shown.
#[derive(Default)]
pub(crate) struct Banners {
    /// The vault was upgraded; the folder holds the backup.
    pub(super) migrated: Option<PathBuf>,
    /// An item changed elsewhere while it was edited.
    pub(super) changed: bool,
    /// An older SweepLoom rewrote the vault after the upgrade.
    pub(super) rewrite: bool,
    /// An import finished: how many logins it made.
    pub(super) import_done: Option<usize>,
    /// The open vault is still format 1: its folder and how many upgrade backups it had,
    /// so the first write that upgrades it shows the Migrated banner whatever wrote it.
    pub(super) v1: Option<(PathBuf, usize)>,
    /// Which of several banners shows.
    pub(super) index: usize,
    /// The vault key was just replaced: the rotation offer is answered (see `rotate::settle`).
    pub(super) rotated: bool,
}

/// A banner kind, most important first (A.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Approval,
    Changed,
    Rewrite,
    Migrated,
    Import,
    Rotate,
}

impl Banners {
    /// What is waiting, most important first.
    pub(super) fn kinds(&self, approvals: bool, rotate: bool) -> Vec<Kind> {
        let mut out = Vec::new();
        if approvals {
            out.push(Kind::Approval);
        }
        if self.changed {
            out.push(Kind::Changed);
        }
        if self.rewrite {
            out.push(Kind::Rewrite);
        }
        if self.migrated.is_some() {
            out.push(Kind::Migrated);
        }
        if self.import_done.is_some() {
            out.push(Kind::Import);
        }
        if rotate {
            out.push(Kind::Rotate);
        }
        out
    }

    /// What the load found about the format: an older SweepLoom wrote version 1 back over
    /// an upgraded file (`rewrite`), and which folder to watch for the upgrade.
    pub(super) fn on_format(
        &mut self,
        folder: Option<&std::path::Path>,
        old: Option<Vec<PathBuf>>,
    ) {
        self.v1 = None;
        if let (Some(folder), Some(backups)) = (folder, old) {
            self.rewrite |= !backups.is_empty();
            self.v1 = Some((folder.to_path_buf(), backups.len()));
        }
    }

    /// After a write: a new upgrade backup means this build just upgraded the file.
    pub(super) fn check_upgrade(&mut self) {
        let Some((folder, count)) = &self.v1 else {
            return;
        };
        let now = super::restore::v1_backups(folder);
        if now.len() > *count {
            self.migrated = now.last().cloned();
            self.v1 = None;
        }
    }

    /// Drop one kind.
    pub(super) fn dismiss(&mut self, kind: Kind) {
        match kind {
            Kind::Changed => self.changed = false,
            Kind::Rewrite => self.rewrite = false,
            Kind::Migrated => self.migrated = None,
            Kind::Import => self.import_done = None,
            Kind::Approval | Kind::Rotate => {}
        }
        self.index = 0;
    }
}

/// The banner under the toolbar: one 32-pt row and an 8-pt gap, or nothing.
pub(super) fn banner(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let rotate = super::rotate::settle(app);
    let kinds = app.vault.banners.kinds(app.vault.approvals.any(), rotate);
    if kinds.is_empty() {
        return;
    }
    let shown = kinds[app.vault.banners.index.min(kinds.len() - 1)];
    let more = kinds.len() - 1;
    let tone = if shown == Kind::Approval {
        Tone::Caution
    } else {
        Tone::Info
    };
    let fill = theme::tone_bg(ui, tone);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    ui.painter().rect_filled(rect, theme::RADIUS, fill);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(10.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    row(app, &mut child, shown, rect);
    if more > 0 {
        let at = egui::Rect::from_min_size(rect.right_top() - vec2(78.0, 0.0), vec2(70.0, 32.0));
        let mut chip = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(at)
                .layout(Layout::right_to_left(Align::Center)),
        );
        if widgets::link_chip(&mut chip, &format!("{more} more \u{25b8}")).clicked() {
            app.vault.banners.index = (app.vault.banners.index + 1) % kinds.len();
        }
    }
    ui.add_space(theme::SM);
}

fn row(app: &mut SweepLoomApp, ui: &mut egui::Ui, kind: Kind, rect: egui::Rect) {
    let text = |ui: &mut egui::Ui, text: &str| {
        let width = (ui.available_width() - 190.0).max(60.0);
        ui.add_sized(
            vec2(width, 20.0),
            egui::Label::new(RichText::new(text).size(13.0)).truncate(),
        )
        .on_hover_text(text);
    };
    match kind {
        Kind::Approval => super::approvals::row(app, ui, rect),
        Kind::Changed => {
            text(
                ui,
                "This item changed elsewhere. Your edits are kept; review and save again.",
            );
            if widgets::button(ui, "Dismiss", true).clicked() {
                app.vault.banners.dismiss(kind);
            }
        }
        Kind::Rewrite => {
            text(
                ui,
                "An older SweepLoom rewrote this vault. Items saved since the upgrade may be missing.",
            );
            if widgets::button(ui, "Dismiss", true).clicked() {
                app.vault.banners.dismiss(kind);
            }
        }
        Kind::Migrated => {
            let folder = parts::plain(&app.vault.folder, 40);
            text(
                ui,
                &format!(
                    "Vault upgraded to format 2. A copy of the old file is in {folder}. Older SweepLoom builds, including an older sweeploom command-line tool, cannot open it."
                ),
            );
            if widgets::button(ui, "Open folder", true).clicked() {
                parts::open_folder(std::path::Path::new(app.vault.folder.trim()));
            }
            if widgets::button(ui, "Dismiss", true).clicked() {
                app.vault.banners.dismiss(kind);
            }
        }
        Kind::Import => import_row(app, ui, text),
        Kind::Rotate => super::rotate::row(app, ui, text),
    }
}

fn import_row(app: &mut SweepLoomApp, ui: &mut egui::Ui, text: impl Fn(&mut egui::Ui, &str)) {
    let count = app.vault.banners.import_done.unwrap_or(0);
    let bin = crate::os_words::trash_name();
    text(
        ui,
        &format!("Imported {count} logins. The CSV file holds your passwords in plain text."),
    );
    if app.vault.import.file().is_some()
        && widgets::button(ui, &format!("Move it to the {bin}"), true).clicked()
    {
        let home = app.locations.home.clone();
        let message = app.vault.import.trash_file(&home);
        app.vault.toasts.info(message, std::time::Instant::now());
        app.vault.banners.dismiss(Kind::Import);
    }
    if widgets::button(ui, "Keep it", true).clicked() {
        app.vault.banners.dismiss(Kind::Import);
    }
}

/// "Your vault is empty" (440 x 220).
pub(super) fn empty_vault(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    centered_card(ui, vec2(440.0, 220.0), |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        hero(ui, parts::key(), 40.0);
        ui.label(RichText::new("Your vault is empty").size(18.0).strong());
        widgets::caption(
            ui,
            "Add your first password, or bring them in from a browser or another password manager.",
        );
        ui.horizontal(|ui| {
            if widgets::primary_button(ui, "+ New login").clicked() {
                app.vault.start_new(Category::Login, false);
            }
            if widgets::button(ui, "Import\u{2026}", true).clicked() {
                app.vault.import.open_dialog();
            }
            if widgets::button(ui, "Generate a password", true).clicked() {
                app.vault
                    .generator
                    .start(super::generator::Target::Copy, None, &app.prefs.vault);
            }
        });
    });
}

/// Six muted bars while the list loads.
pub(super) fn skeleton(ui: &mut egui::Ui, height: f32) {
    let fill = theme::inset(ui);
    let rows = ((height / 48.0) as usize).clamp(1, 6);
    for _ in 0..rows {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
        let tile = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(32.0, 32.0));
        ui.painter().rect_filled(tile, 8.0, fill);
        for (y, w) in [(12.0, 0.55), (28.0, 0.35)] {
            let bar = egui::Rect::from_min_size(
                egui::pos2(tile.right() + 10.0, rect.top() + y),
                vec2((rect.width() - 60.0) * w, 8.0),
            );
            ui.painter().rect_filled(bar, 4.0, fill);
        }
    }
}

/// The list has no rows: say why.
pub(super) fn no_rows(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    ui.add_space(theme::LG);
    let query = app.vault.view.query.trim().to_owned();
    if !query.is_empty() {
        ui.add(
            egui::Label::new(format!(
                "No items match \u{201c}{}\u{201d}.",
                parts::plain(&query, 40)
            ))
            .wrap(),
        );
        if widgets::button(ui, "Clear search", true).clicked() {
            app.vault.view.query.clear();
        }
        return;
    }
    match app.vault.view.filter {
        Filter::Trash => {
            muted_wrap(ui, "Trash is empty. Deleted items stay here for 30 days.");
        }
        Filter::Attention => {
            tone_line(
                ui,
                "Nothing needs attention. No weak, reused or old passwords.",
                Tone::Ok,
            );
        }
        _ => {
            muted_wrap(ui, "No items here.");
        }
    }
}

fn muted_wrap(ui: &mut egui::Ui, text: &str) {
    widgets::caption(ui, text);
}
