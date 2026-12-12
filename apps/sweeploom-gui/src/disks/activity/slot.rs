//! One disk of the recorder: its rings, the last counters and the pending temperature.

use sweeploom_disks::activity::{Counters, Device, DiskPoint, point_from, rates};
use sweeploom_disks::{DiskError, DiskId};
use sweeploom_history::tiered::Tiered;

use super::series::{FLAG_NO_LOAD, Info};

/// A disk the recorder reads.
pub(super) struct Slot {
    pub local: String,
    pub key: String,
    pub tiered: Tiered<DiskPoint>,
    pub info: Info,
    pub id: Option<DiskId>,
    pub prev: Option<Counters>,
    pub temp: Option<i16>,
    pub dirty: bool,
}

impl Slot {
    pub(super) fn new(device: &Device, key: &str, tiered: Tiered<DiskPoint>) -> Self {
        Self {
            local: device.local.clone(),
            key: key.to_owned(),
            tiered,
            info: Info {
                local: device.local.clone(),
                name: device.name.clone(),
                number: device.number,
                ..Info::default()
            },
            id: None,
            prev: None,
            temp: None,
            dirty: false,
        }
    }

    /// One reading: a point, a gap after a reset, or just the baseline for the next interval.
    pub(super) fn record(&mut self, result: Result<Counters, DiskError>, now: u32) {
        let Ok(counters) = result else {
            self.prev = None;
            return;
        };
        match self.prev.as_ref().map(|prev| rates(prev, &counters)) {
            Some(Some(r)) => {
                let mut point = point_from(&r, now, self.temp.take());
                if r.busy_pct.is_none() {
                    point.flags |= FLAG_NO_LOAD;
                }
                self.tiered.push(point, r.secs);
                self.dirty = true;
            }
            Some(None) => {
                self.tiered.gap(now);
                self.dirty = true;
            }
            None => {}
        }
        self.prev = Some(counters);
    }
}
