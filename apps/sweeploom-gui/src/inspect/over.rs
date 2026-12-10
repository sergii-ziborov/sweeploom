//! Opening the Inspector above a metric modal (Add-on M0).

use eframe::egui;

use super::{Inspect, InspectTab, Subject};

impl Inspect {
    /// [`open`](Self::open) above a metric modal: a 60-alpha veil, and the Inspector moves itself to the
    /// top while it fades in. Closing it returns focus to the row that opened it.
    #[allow(dead_code)] // Called by the Overview metric modals (package O).
    pub(crate) fn open_over(&mut self, subject: Subject, tab: InspectTab, from: Option<egui::Id>) {
        self.open(subject, tab, from);
        if let Some(open) = &mut self.open {
            open.over = true;
        }
    }

    /// The open Inspector sits over a metric modal.
    #[cfg(test)]
    pub(crate) fn is_over(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.over)
    }
}
