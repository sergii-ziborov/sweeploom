//! What the hub thread (package B2) feeds into Drives, and the device subscription.

use super::{DriveId, DriveRow, Drives, VaultSignal, flow};

impl Drives {
    /// Disks may subscribe to refresh on arrival and removal. The stub's channel never delivers.
    pub(crate) fn subscribe(
        &mut self,
    ) -> crossbeam_channel::Receiver<sweeploom_devices::DeviceEvent> {
        crossbeam_channel::unbounded().1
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
