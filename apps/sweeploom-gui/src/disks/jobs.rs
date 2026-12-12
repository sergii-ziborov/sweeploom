//! Background jobs behind the Disks screen: snapshot, health and the file map. Owner: D1.
//!
//! One thread per job (`std::thread` plus `catch_unwind`, like `scan_job.rs`), results over a
//! `crossbeam_channel`. A job has a stop flag; `Data` drops the receiver of a superseded job.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use sweeploom_disks::{
    Analysis, BitLocker, ClusterMap, DiskBackend, DiskError, DiskHealth, DiskId, DiskSnapshot,
    Platform, SampleInput, VolumeId,
};

use super::data::Data;

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;

/// Snapshots are never read more often than this.
pub(super) const DEBOUNCE: Duration = Duration::from_secs(1);
/// How often the data refresh while the screen is up and focused.
pub(super) const AUTO_REFRESH: Duration = Duration::from_secs(15);
/// BitLocker answers arrive a few seconds after the snapshot that asked for them.
pub(super) const BITLOCKER_FOLLOW_UP: Duration = Duration::from_secs(6);

/// What is running now, for toolbars and badges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JobProgress {
    /// Short text such as "Placing files".
    pub label: String,
    /// Items done.
    pub done: u32,
    /// Items in all.
    pub total: u32,
    /// The job can be cancelled.
    pub cancellable: bool,
}

/// Messages of the snapshot job.
pub(super) enum SnapMsg {
    /// The snapshot, or why it failed.
    Snapshot(Result<Box<DiskSnapshot>, DiskError>),
    /// Health of one disk.
    Health(DiskId, Box<Result<DiskHealth, DiskError>>),
    /// Nothing more is coming.
    Finished,
}

/// Messages of the map job.
pub(super) enum MapMsg {
    /// Files placed so far and files in all.
    Progress(u32, u32),
    /// The finished map, or why there is none.
    Done(Result<ClusterMap, DiskError>),
}

/// A running job: its channel, its stop flag and when it started.
pub(super) struct Running<T> {
    /// Results.
    pub rx: Receiver<T>,
    /// Set to ask the job to stop.
    pub stop: Arc<AtomicBool>,
    /// When it started.
    pub started: Instant,
}

impl<T> Running<T> {
    /// Ask the job to stop. Its thread ends by itself.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn spawn<T: Send + 'static>(
    name: &str,
    body: impl FnOnce(&Sender<T>, &Arc<AtomicBool>) + Send + 'static,
    on_panic: impl FnOnce(&Sender<T>) + Send + 'static,
) -> Running<T> {
    let (tx, rx) = unbounded();
    let stop = Arc::new(AtomicBool::new(false));
    let (thread_tx, thread_stop) = (tx, Arc::clone(&stop));
    let _ = thread::Builder::new().name(name.to_owned()).spawn(move || {
        if catch_unwind(AssertUnwindSafe(|| body(&thread_tx, &thread_stop))).is_err() {
            on_panic(&thread_tx);
        }
    });
    Running {
        rx,
        stop,
        started: Instant::now(),
    }
}

/// Read the snapshot, then the health of every disk.
pub(super) fn spawn_snapshot(backend: Arc<dyn DiskBackend>) -> Running<SnapMsg> {
    spawn(
        "disks-snapshot",
        move |tx, stop| {
            let result = backend.snapshot().map(Box::new);
            let disks: Vec<DiskId> = result
                .as_ref()
                .map(|snapshot| snapshot.disks.iter().map(|disk| disk.id.clone()).collect())
                .unwrap_or_default();
            let _ = tx.send(SnapMsg::Snapshot(result));
            for id in disks {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let health = backend.health(&id);
                let _ = tx.send(SnapMsg::Health(id, Box::new(health)));
            }
            let _ = tx.send(SnapMsg::Finished);
        },
        |tx| {
            let error = DiskError::Io("Reading the disks failed unexpectedly.".to_owned());
            let _ = tx.send(SnapMsg::Snapshot(Err(error)));
            let _ = tx.send(SnapMsg::Finished);
        },
    )
}

/// Place files on a volume. With `elevated`, also read the bitmap in-process and merge it.
pub(super) fn spawn_map(
    backend: Arc<dyn DiskBackend>,
    input: SampleInput,
    elevated: bool,
) -> Running<MapMsg> {
    spawn(
        "disks-map",
        move |tx, stop| {
            let progress_tx = tx.clone();
            let mut progress = move |done, total| {
                let _ = progress_tx.send(MapMsg::Progress(done, total));
            };
            let mut result = backend.place(&input, stop, &mut progress);
            if elevated
                && let Ok(map) = result.as_mut()
                && let Ok(bitmap) = backend.bitmap(&input.volume)
            {
                merge_bitmap(map, &bitmap);
            }
            let _ = tx.send(MapMsg::Done(result));
        },
        |tx| {
            let error = DiskError::Io("Placing files failed unexpectedly.".to_owned());
            let _ = tx.send(MapMsg::Done(Err(error)));
        },
    )
}

/// Put a bitmap's bins and master file table into a map of placements.
pub(super) fn merge_bitmap(map: &mut ClusterMap, bitmap: &ClusterMap) {
    map.bins.clone_from(&bitmap.bins);
    map.mft = bitmap.mft;
    if bitmap.total_clusters > 0 {
        map.total_clusters = bitmap.total_clusters;
        map.cluster_bytes = bitmap.cluster_bytes;
    }
}

/// Merge the bitmaps of an analysis into the maps held: a map that exists gets the bins, one
/// that does not is created from the bitmap alone.
pub(super) fn merge_analysis(maps: &mut HashMap<VolumeId, ClusterMap>, analysis: &Analysis) {
    for (volume, bitmap) in &analysis.bitmaps {
        match maps.get_mut(volume) {
            Some(map) => merge_bitmap(map, bitmap),
            None => {
                maps.insert(volume.clone(), bitmap.clone());
            }
        }
    }
}

/// Drop the admin-only parts of the maps of `volumes`: their analysis is no longer current.
pub(super) fn drop_bitmaps(maps: &mut HashMap<VolumeId, ClusterMap>, volumes: &[VolumeId]) {
    for volume in volumes {
        if let Some(map) = maps.get_mut(volume) {
            map.bins = None;
            map.mft = None;
        }
    }
}

/// Everything waiting on `rx` now, and whether its sender is gone.
fn drain<T>(rx: &Receiver<T>) -> (Vec<T>, bool) {
    let mut messages = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(message) => messages.push(message),
            Err(TryRecvError::Empty) => return (messages, false),
            Err(TryRecvError::Disconnected) => return (messages, true),
        }
    }
}

/// Volumes with a drive letter, in disk order.
pub(super) fn lettered_volumes(snapshot: Option<&DiskSnapshot>) -> Vec<VolumeId> {
    snapshot
        .into_iter()
        .flat_map(|snapshot| &snapshot.disks)
        .flat_map(|disk| &disk.partitions)
        .filter_map(|part| part.volume.as_ref())
        .filter(|volume| !volume.letters.is_empty())
        .map(|volume| volume.id.clone())
        .collect()
}

/// A Windows snapshot whose lettered volumes still lack a BitLocker answer.
fn lacks_bitlocker(snapshot: &DiskSnapshot) -> bool {
    snapshot.host.platform == Platform::Windows
        && snapshot
            .disks
            .iter()
            .flat_map(|disk| &disk.partitions)
            .filter_map(|part| part.volume.as_ref())
            .any(|volume| !volume.letters.is_empty() && volume.bitlocker == BitLocker::Unknown)
}

impl Data {
    /// Take what the snapshot job has sent; forget the job when it is over.
    pub(super) fn drain_snapshot(&mut self) {
        let Some(job) = &self.snapshot_job else {
            return;
        };
        let (messages, mut finished) = drain(&job.rx);
        for message in messages {
            match message {
                SnapMsg::Snapshot(Ok(snapshot)) => {
                    self.error = None;
                    self.note_bitlocker(&snapshot);
                    self.accept(*snapshot);
                }
                SnapMsg::Snapshot(Err(error)) => {
                    self.error = Some(format!("Could not read disks: {error}"));
                }
                SnapMsg::Health(id, health) => {
                    if let Ok(health) = *health {
                        self.health.insert(id, health);
                    }
                }
                SnapMsg::Finished => finished = true,
            }
        }
        if finished {
            self.snapshot_job = None;
        }
    }

    /// A snapshot whose lettered volumes still lack a BitLocker answer gets one follow-up
    /// read a few seconds later, when the background query has finished.
    fn note_bitlocker(&mut self, snapshot: &DiskSnapshot) {
        if !lacks_bitlocker(snapshot) {
            self.followed_up = false;
        } else if !self.followed_up {
            self.followed_up = true;
            self.follow_up = Some(Instant::now() + BITLOCKER_FOLLOW_UP);
        }
    }

    /// Take what the map job has sent; keep the map when it ends.
    pub(super) fn drain_map(&mut self) {
        let Some((job, volume, progress)) = &mut self.map_job else {
            return;
        };
        let (messages, gone) = drain(&job.rx);
        let mut done = None;
        for message in messages {
            match message {
                MapMsg::Progress(now, total) => *progress = (now, total),
                MapMsg::Done(result) => {
                    done = Some(result);
                    break;
                }
            }
        }
        let Some(result) = done.or_else(|| gone.then_some(Err(DiskError::Cancelled))) else {
            return;
        };
        let volume = volume.clone();
        self.map_job = None;
        match result {
            Ok(mut map) => {
                if map.bins.is_none()
                    && let Some(old) = self.maps.get(&volume)
                {
                    merge_bitmap(&mut map, old);
                }
                self.maps.insert(volume, map);
            }
            Err(DiskError::Cancelled) => {}
            Err(error) => self.map_error = Some(format!("Could not place files: {error}")),
        }
    }
}
