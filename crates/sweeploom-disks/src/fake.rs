//! The fake backend and runner: a deterministic two-disk machine for tests and shots.
//!
//! [`pair`] gives a backend and a runner that share one in-memory layout, so an
//! operation the runner "performs" shows up in the next snapshot.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::{Sender, unbounded};

use crate::fake_data::{self, NOW_MS};
use crate::fake_map;
use crate::fake_ops;
use crate::model::{Disk, DiskId, DiskSnapshot};
use crate::model_more::{ClusterMap, DiskHealth, SampleInput};
use crate::model_ops::OpKind;
use crate::model_plan::{OpEvent, OpRequest, Phase};
use crate::model_volume::{Volume, VolumeId};
use crate::{DiskBackend, DiskError, OpHandle, OpRunner};

type Layout = Arc<Mutex<Vec<Disk>>>;

fn lock(layout: &Layout) -> std::sync::MutexGuard<'_, Vec<Disk>> {
    layout
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A backend and a runner over one shared fake layout.
#[must_use]
pub fn pair() -> (FakeBackend, FakeRunner) {
    let layout: Layout = Arc::new(Mutex::new(fake_data::disks()));
    (
        FakeBackend {
            layout: Arc::clone(&layout),
        },
        FakeRunner {
            layout,
            step: Duration::from_millis(150),
        },
    )
}

/// Read side of the fake machine.
pub struct FakeBackend {
    layout: Layout,
}

impl FakeBackend {
    /// A backend with its own layout.
    #[must_use]
    pub fn new() -> Self {
        pair().0
    }

    fn volume(&self, id: &VolumeId) -> Option<Volume> {
        let disks = lock(&self.layout);
        disks
            .iter()
            .flat_map(|disk| &disk.partitions)
            .filter_map(|part| part.volume.as_ref())
            .find(|volume| &volume.id == id)
            .cloned()
    }
}

impl Default for FakeBackend {
    fn default() -> Self {
        Self::new()
    }
}

fn clusters_of(volume: &Volume) -> u64 {
    volume.total / u64::from(volume.cluster.max(1))
}

fn empty_map(volume: &Volume) -> ClusterMap {
    ClusterMap {
        volume: volume.id.clone(),
        total_clusters: clusters_of(volume),
        cluster_bytes: volume.cluster,
        bins: None,
        mft: None,
        files: Vec::new(),
        sampled: 0,
        skipped: 0,
        taken_ms: NOW_MS,
    }
}

impl DiskBackend for FakeBackend {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        Ok(DiskSnapshot {
            disks: lock(&self.layout).clone(),
            host: fake_data::host(),
            taken_ms: NOW_MS,
            elevated: false,
            notes: Vec::new(),
        })
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        fake_data::health(disk).ok_or(DiskError::NotFound)
    }

    fn place(
        &self,
        input: &SampleInput,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        let volume = self.volume(&input.volume).ok_or(DiskError::NotFound)?;
        let letter = volume.letters.first().copied().unwrap_or(' ');
        let mut map = empty_map(&volume);
        // D: carries bins in the fake so the Layout shots show the map without admin.
        if letter == 'D' {
            map.bins = Some(fake_map::bins(
                map.total_clusters,
                volume.free,
                volume.total,
            ));
        }
        let files = fake_map::placements(letter, map.total_clusters, volume.cluster);
        let total = files.len() as u32;
        for (index, file) in files.into_iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return Err(DiskError::Cancelled);
            }
            map.files.push(file);
            progress(index as u32 + 1, total);
        }
        map.sampled = total + 3;
        map.skipped = 3;
        Ok(map)
    }

    fn bitmap(&self, volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        let volume = self.volume(volume).ok_or(DiskError::NotFound)?;
        match volume.letters.first() {
            Some('D' | 'E') => {
                let mut map = empty_map(&volume);
                map.bins = Some(fake_map::bins(
                    map.total_clusters,
                    volume.free,
                    volume.total,
                ));
                Ok(map)
            }
            _ => Err(DiskError::Denied { admin_helps: true }),
        }
    }
}

/// Write side of the fake machine. Each run takes about a second and changes the layout.
pub struct FakeRunner {
    layout: Layout,
    step: Duration,
}

impl FakeRunner {
    /// The same runner with another delay between progress steps (tests use zero).
    #[must_use]
    pub fn with_step(mut self, step: Duration) -> Self {
        self.step = step;
        self
    }
}

fn describe(op: &OpKind) -> &'static str {
    match op {
        OpKind::Check => "Scanning the file system",
        OpKind::Repair { .. } => "Repairing",
        OpKind::Optimize { .. } => "Optimizing",
        OpKind::Format { .. } => "Formatting",
        OpKind::Delete => "Removing the partition",
        OpKind::NewVolume { .. } => "Creating the volume",
        OpKind::Resize { .. } => "Resizing",
        OpKind::SetLetter { .. } => "Changing the drive letter",
        OpKind::SetLabel { .. } => "Changing the label",
        OpKind::Analyze => "Reading disk details",
        OpKind::Clone { .. } => "Cloning the disk",
    }
}

fn run(
    layout: &Layout,
    step: Duration,
    request: &OpRequest,
    tx: &Sender<OpEvent>,
    cancel: &crossbeam_channel::Receiver<()>,
) {
    let send = |event: OpEvent| {
        let _ = tx.send(event);
    };
    send(OpEvent::Hello { pid: 0 });
    for phase in [Phase::Recheck, Phase::Lock, Phase::Run] {
        send(OpEvent::Phase(phase));
    }
    send(OpEvent::Log(format!(
        "Fake run of {}",
        describe(&request.op)
    )));
    for index in 1..=5_u32 {
        if cancel.try_recv().is_ok() {
            send(done(
                false,
                "Cancelled before anything changed.",
                None,
                None,
            ));
            return;
        }
        std::thread::sleep(step);
        send(OpEvent::Progress {
            pct: Some(index as f32 * 20.0),
            text: format!("{} ({index} of 5)", describe(&request.op)),
        });
    }
    send(OpEvent::Phase(Phase::Verify));
    let mut disks = lock(layout);
    let result = fake_ops::apply(&mut disks, &request.target, &request.op);
    let after = disks
        .iter()
        .find(|disk| disk.id.unique == request.target.disk.unique)
        .map(crate::fingerprint::of_disk);
    let analysis = match (
        &request.op,
        disks
            .iter()
            .find(|d| d.id.unique == request.target.disk.unique),
    ) {
        (OpKind::Analyze, Some(disk)) => {
            Some(fake_data::analysis(disk, after.as_deref().unwrap_or("")))
        }
        _ => None,
    };
    drop(disks);
    match result {
        Ok(()) => send(done(true, "Done (fake).", analysis, after)),
        Err(text) => send(done(false, &text, None, after)),
    }
}

fn done(
    ok: bool,
    text: &str,
    analysis: Option<crate::model_more::Analysis>,
    after: Option<String>,
) -> OpEvent {
    OpEvent::Done {
        ok,
        text: text.to_owned(),
        analysis,
        fingerprint_after: after,
    }
}

impl OpRunner for FakeRunner {
    fn start(&self, request: OpRequest) -> Result<OpHandle, DiskError> {
        let (tx, events) = unbounded();
        let (cancel, cancel_rx) = unbounded();
        let (layout, step) = (Arc::clone(&self.layout), self.step);
        std::thread::Builder::new()
            .name("sweeploom-fake-disk-op".into())
            .spawn(move || run(&layout, step, &request, &tx, &cancel_rx))
            .map_err(|error| DiskError::Io(error.to_string()))?;
        Ok(OpHandle { events, cancel })
    }
}

#[cfg(test)]
#[path = "fake_tests.rs"]
mod tests;
