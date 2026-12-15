//! What the hub thread (package B2) feeds into Drives, and the device subscription.

use super::state::RunStatus;
use super::{DriveId, DriveRow, Drives, VaultSignal, flow, link};
use crate::theme::Tone;

impl Drives {
    /// Disks may subscribe to refresh on arrival and removal. A subscriber makes the guard
    /// thread listen; an inert `Drives` (tests, fake shots, the Store edition) never delivers.
    pub(crate) fn subscribe(
        &mut self,
    ) -> crossbeam_channel::Receiver<sweeploom_devices::DeviceEvent> {
        self.link.subscribe()
    }

    /// Sync one drive, or every connected drive when `id` is `None`. With the guard thread
    /// running the guard queues the run; otherwise the worker gets it at once.
    pub(crate) fn sync_now(&mut self, id: Option<&DriveId>) {
        if self.link.active() {
            if let Some(text) = id.and_then(|id| flow::refusal(self, &id.0)) {
                return flow::toast(self, text, Tone::Caution);
            }
            return self.link.sync_now(id);
        }
        match id {
            Some(id) => {
                flow::request_sync(self, &id.0, true, None);
            }
            None => {
                let ids: Vec<String> = self
                    .rows()
                    .into_iter()
                    .filter(|row| row.present)
                    .map(|row| row.id.0)
                    .collect();
                for id in ids {
                    flow::request_sync(self, &id, false, None);
                }
            }
        }
    }

    /// Stop the running job of a drive.
    pub(crate) fn stop(&mut self, id: &DriveId) {
        self.worker.stop(&id.0);
        // A stopped strip ends with no run status: the guard must hear that the run is over.
        if !self.worker.holds(&id.0) {
            link::finished(self, &id.0, RunStatus::Finished { done: false });
        }
    }

    /// The hub's view of each drive: presence, letter, armed. Package B2 calls this.
    pub(crate) fn apply_hub_rows(&mut self, rows: Vec<DriveRow>) {
        self.hub = rows;
    }

    /// Windows is locked: auto runs wait for sign-in. Package B2 calls this.
    pub(crate) fn set_windows_locked(&mut self, locked: bool) {
        self.windows_locked = locked;
    }

    /// Queue a signal for the vault. Package B2 calls this.
    pub(crate) fn push_vault_signal(&mut self, signal: VaultSignal) {
        self.signals.push(signal);
    }

    /// Remember a drive's GUID path on this PC (`drive-sync.local.json`). Package B2 calls this.
    pub(crate) fn set_guid(&mut self, id: &DriveId, guid: &str) {
        if self.guids.get(&id.0).map(String::as_str) != Some(guid) {
            self.guids.insert(id.0.clone(), guid.to_owned());
            flow::persist_guids(self);
        }
    }
}
