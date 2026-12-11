//! The status rows of the panel (D.2): the vault row and one row per connected drive, with its
//! progress bar and its stop or sync button.

use eframe::egui::{self, Align, CursorIcon, Rect, Sense, pos2, vec2};

use super::super::actions::Action;
use super::super::model::{self, ROW_H};
use super::super::paint;
use super::Pass;
use crate::drives::{DriveRow, RowState};
use crate::icons::{Glyph, TabGlyph, VaultGlyph};
use crate::theme;
use crate::widgets::Tone;

impl Pass<'_> {
    pub(super) fn status_rows(&mut self) {
        self.vault_row();
        let shown = self.input.shown_drives().len();
        for (index, row) in self.input.shown_drives().iter().enumerate() {
            let more = if index + 1 == shown {
                self.input.more_drives()
            } else {
                0
            };
            self.drive_row(row, more);
        }
    }

    fn vault_row(&mut self) {
        let rect = self.inner(ROW_H);
        self.button(rect, "row-vault", &Action::OpenVault, true);
        let (text, tone) = model::vault_status(self.input.vault);
        self.glyph(
            Glyph::Vault(VaultGlyph::Key),
            pos2(rect.left() + 15.0, rect.center().y),
            14.0,
            theme::accent(),
        );
        let name = Rect::from_min_max(
            pos2(rect.left() + 30.0, rect.top()),
            pos2(rect.left() + 98.0, rect.bottom()),
        );
        paint::text(self.ui, name, "Vault", 12.0, self.ink(), Align::Min);
        let status = Rect::from_min_max(
            pos2(rect.left() + 102.0, rect.top()),
            pos2(rect.right() - 8.0, rect.bottom()),
        );
        paint::text(
            self.ui,
            status,
            &text,
            12.0,
            theme::tone(self.ui, tone),
            Align::Min,
        );
        self.y += ROW_H;
    }

    fn drive_row(&mut self, row: &DriveRow, more: usize) {
        let rect = self.inner(ROW_H);
        self.button(
            rect,
            &format!("row-{}", row.id.0),
            &Action::OpenSync(row.id.clone()),
            true,
        );
        self.glyph(
            Glyph::Vault(VaultGlyph::Drive),
            pos2(rect.left() + 15.0, rect.center().y),
            14.0,
            theme::accent(),
        );
        let name_right = if row.attention {
            rect.left() + 82.0
        } else {
            rect.left() + 98.0
        };
        let name = Rect::from_min_max(
            pos2(rect.left() + 30.0, rect.top()),
            pos2(name_right, rect.bottom()),
        );
        paint::text(self.ui, name, &row.name, 12.0, self.ink(), Align::Min);
        if row.attention {
            self.attention_badge(pos2(rect.left() + 90.0, rect.center().y));
        }
        let (mut text, tone) = model::drive_status(row);
        if more > 0 {
            text = format!("{text} · +{more} more");
        }
        let running = matches!(row.state, RowState::Running { .. });
        let button =
            Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(24.0, 22.0));
        let text_right = if running {
            rect.left() + 178.0
        } else {
            button.left() - 6.0
        };
        let status = Rect::from_min_max(
            pos2(rect.left() + 102.0, rect.top()),
            pos2(text_right, rect.bottom()),
        );
        paint::text(
            self.ui,
            status,
            &text,
            12.0,
            theme::tone(self.ui, tone),
            Align::Min,
        );
        if row.armed {
            let at = paint::width_of(self.ui, &text, 12.0).min(status.width());
            self.glyph(
                Glyph::Tab(TabGlyph::Lock),
                pos2(status.left() + at + 10.0, rect.center().y),
                11.0,
                self.muted(),
            );
        }
        if let RowState::Running { pct } = row.state {
            let bar = Rect::from_center_size(
                pos2(
                    (rect.left() + 182.0 + button.left() - 6.0) / 2.0,
                    rect.center().y,
                ),
                vec2(button.left() - 6.0 - (rect.left() + 182.0), 4.0),
            );
            paint::progress(self.ui, bar, pct);
        }
        self.drive_button(button, row);
        self.y += ROW_H;
    }

    fn attention_badge(&self, center: egui::Pos2) {
        let color = theme::tone(self.ui, Tone::Warn);
        self.ui.painter().circle_filled(center, 6.0, color);
        let rect = Rect::from_center_size(center, vec2(12.0, 12.0));
        paint::text(
            self.ui,
            rect,
            "!",
            10.0,
            self.ui.visuals().window_fill,
            Align::Center,
        );
    }

    /// The per-drive button: stop while running, sync otherwise.
    fn drive_button(&mut self, rect: Rect, row: &DriveRow) {
        let (action, enabled) = match row.state {
            RowState::Running { .. } => (Action::StopDrive(row.id.clone()), true),
            RowState::Idle { .. } | RowState::NeedsReview | RowState::Failed => {
                (Action::SyncDrive(row.id.clone()), true)
            }
            _ => return,
        };
        let id = format!("btn-{}", row.id.0);
        let response = self
            .ui
            .interact(rect, self.ui.id().with(id), Sense::click());
        let hovered = response.hovered();
        paint::highlight(self.ui, rect, hovered, false);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() && enabled {
            self.picked = Some(action.clone());
        }
        let color = self.ink();
        if matches!(action, Action::StopDrive(_)) {
            let square = Rect::from_center_size(rect.center(), vec2(8.0, 8.0));
            self.ui.painter().rect_filled(square, 1.5, color);
        } else {
            self.glyph(Glyph::Vault(VaultGlyph::Sync), rect.center(), 14.0, color);
        }
    }
}
