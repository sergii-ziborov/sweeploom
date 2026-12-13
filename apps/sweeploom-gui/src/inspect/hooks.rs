//! Hooks for tests and the shot tour: they open or seed the Inspector without a click.

use std::time::Instant;

use eframe::egui;
use sweeploom_core::ProcessKey;

use super::Inspect;
use super::{DiskEntry, Ghost, InspectTab, Subject, fixtures};

impl Inspect {
    /// Open a process that already ended. History only lists live processes today,
    /// so the first caller is the Network package's flow rows.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn open_ghost(&mut self, key: ProcessKey, ghost: Ghost, from: Option<egui::Id>) {
        self.open(Subject::Process(key), InspectTab::Overview, from);
        if let Some(open) = &mut self.open {
            open.ghost = Some(ghost);
        }
    }

    /// Open the Network tab on the Map view (shot tour only: a map click now
    /// opens the node modal).
    #[cfg(debug_assertions)]
    pub(crate) fn open_map(&mut self, subject: Subject, from: Option<egui::Id>) {
        self.open(subject, InspectTab::Network, from);
        if let Some(open) = &mut self.open {
            open.net.view = crate::netview::ModalView::Map;
        }
    }

    /// Test and shot hook: seed a Disk tab listing. A refused listing also seeds
    /// readable I/O, so the tiles show the case where only the files are denied.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake_disk(&mut self, key: ProcessKey, entry: DiskEntry) {
        if matches!(entry.listing, sweeploom_procio::Listing::Denied(_)) {
            fixtures::seed_io(&mut self.io, key, Instant::now());
        }
        self.disk.inject(key, entry);
    }
}
