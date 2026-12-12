//! Device events for Disks: a volume that arrives or leaves refreshes the snapshot at once instead
//! of waiting for the 15-second timer. The one watcher thread lives in `drives`; this only reads
//! what it publishes.

use crossbeam_channel::Receiver;
use sweeploom_devices::DeviceEvent;

/// The subscription, taken the first time the Disks page is shown.
#[derive(Default)]
pub(crate) struct Devices {
    rx: Option<Receiver<DeviceEvent>>,
}

impl Devices {
    /// A subscription was taken.
    pub(crate) fn watching(&self) -> bool {
        self.rx.is_some()
    }

    /// Keep the receiver.
    pub(crate) fn watch(&mut self, rx: Receiver<DeviceEvent>) {
        self.rx = Some(rx);
    }

    /// Drain the events; true when a volume came, went or was locked or unlocked.
    pub(crate) fn volumes_changed(&self) -> bool {
        let Some(rx) = &self.rx else {
            return false;
        };
        let mut changed = false;
        for event in rx.try_iter() {
            changed |= matches!(
                event,
                DeviceEvent::Arrived(_)
                    | DeviceEvent::Removed(_)
                    | DeviceEvent::MediaRemoved(_)
                    | DeviceEvent::VolumeLock(_)
                    | DeviceEvent::VolumeUnlock(_)
            );
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_volume_events_ask_for_a_refresh() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut devices = Devices::default();
        assert!(!devices.watching() && !devices.volumes_changed());
        devices.watch(rx);
        assert!(devices.watching());
        tx.send(DeviceEvent::SessionLocked).unwrap();
        tx.send(DeviceEvent::DisplayOff).unwrap();
        assert!(!devices.volumes_changed());
        tx.send(DeviceEvent::Arrived("V:".into())).unwrap();
        assert!(devices.volumes_changed());
        assert!(!devices.volumes_changed(), "the events were taken");
        tx.send(DeviceEvent::Removed("V:".into())).unwrap();
        assert!(devices.volumes_changed());
    }
}
