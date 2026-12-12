//! Toasts of the Vault: a short info line, and "Moved X to Trash. Undo" for 8 seconds.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, RichText};

use crate::theme;
use crate::widgets;

/// How long the Undo toast stays.
pub(crate) const UNDO_SECS: u64 = 8;
/// How long an info toast stays.
const INFO_SECS: u64 = 4;

/// What a toast offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Text only.
    Info,
    /// Put the trashed item back.
    Undo {
        /// The item's id.
        name: String,
    },
}

/// One toast.
#[derive(Clone, Debug)]
pub(crate) struct Toast {
    /// The sentence.
    pub text: String,
    /// What it offers.
    pub kind: Kind,
    until: Instant,
}

/// What the person did with a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Nothing.
    None,
    /// Undo for this item id.
    Undo(String),
}

/// The toast on screen, at most one.
#[derive(Default)]
pub(crate) struct Toasts {
    current: Option<Toast>,
}

impl Toasts {
    /// A text toast.
    pub(crate) fn info(&mut self, text: impl Into<String>, now: Instant) {
        self.current = Some(Toast {
            text: text.into(),
            kind: Kind::Info,
            until: now + Duration::from_secs(INFO_SECS),
        });
    }

    /// "Moved {title} to {trash}. Undo".
    pub(crate) fn trashed(&mut self, name: &str, title: &str, now: Instant) {
        self.current = Some(Toast {
            text: format!("Moved {title} to {}.", crate::os_words::trash_name()),
            kind: Kind::Undo {
                name: name.to_owned(),
            },
            until: now + Duration::from_secs(UNDO_SECS),
        });
    }

    /// Drop a toast that ran out. True when one was dropped.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let gone = self
            .current
            .as_ref()
            .is_some_and(|toast| toast.until <= now);
        if gone {
            self.current = None;
        }
        gone
    }

    /// Remove the toast (lock).
    pub(crate) fn clear(&mut self) {
        self.current = None;
    }

    /// The toast on screen.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn current(&self) -> Option<&Toast> {
        self.current.as_ref()
    }

    /// Time until it goes.
    #[must_use]
    pub(crate) fn next_due(&self, now: Instant) -> Option<Duration> {
        self.current
            .as_ref()
            .map(|toast| toast.until.saturating_duration_since(now))
    }

    /// Draw it at the bottom centre of `area`. Undo takes the toast away.
    pub(crate) fn draw(&mut self, ctx: &egui::Context, area: egui::Rect) -> Act {
        let Some(toast) = self.current.clone() else {
            return Act::None;
        };
        let mut act = Act::None;
        egui::Area::new(egui::Id::new("vault.toast"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(area.center().x, area.bottom() - 12.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(theme::card_fill(ui))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&toast.text).size(13.5));
                            if let Kind::Undo { name } = &toast.kind
                                && widgets::button(ui, "Undo", true).clicked()
                            {
                                act = Act::Undo(name.clone());
                            }
                        });
                    });
            });
        if matches!(act, Act::Undo(_)) {
            self.current = None;
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_undo_toast_lasts_eight_seconds_and_then_goes() {
        let mut toasts = Toasts::default();
        let t0 = Instant::now();
        toasts.trashed("github-work", "GitHub (work)", t0);
        let toast = toasts.current().unwrap();
        assert!(toast.text.contains("GitHub (work)"));
        assert_eq!(
            toast.kind,
            Kind::Undo {
                name: "github-work".into()
            }
        );
        assert!(!toasts.expire(t0 + Duration::from_secs(7)));
        assert!(toasts.expire(t0 + Duration::from_secs(8)));
        assert!(toasts.current().is_none());
    }

    #[test]
    fn an_info_toast_replaces_the_one_before() {
        let mut toasts = Toasts::default();
        let now = Instant::now();
        toasts.trashed("a", "A", now);
        toasts.info("Copied password.", now);
        assert_eq!(toasts.current().unwrap().kind, Kind::Info);
    }
}
