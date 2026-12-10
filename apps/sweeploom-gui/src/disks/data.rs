//! Reads and jobs behind the Disks screen. Owner: D1. The API below is frozen (Disks P0).
//!
//! **Stub.** With a fake backend every read runs inline, so tests and shots see data at once
//! and no thread ever starts. With a real backend the requests are only recorded until D1
//! lands the job threads of section 9.

use std::collections::HashMap;

use eframe::egui;
use sweeploom_disks::{
    Analysis, ClusterMap, DiskBackend, DiskHealth, DiskId, DiskSnapshot, Platform, SampleInput,
    VolumeId, fingerprint,
};

pub(crate) use super::jobs::JobProgress;

/// Snapshot, health, maps and analyses, and the jobs that fill them.
pub(crate) struct Data {
    backend: Box<dyn DiskBackend>,
    /// Reads run inline (fake backend).
    inline: bool,
    snapshot: Option<DiskSnapshot>,
    health: HashMap<DiskId, DiskHealth>,
    maps: HashMap<VolumeId, ClusterMap>,
    analyses: Vec<Analysis>,
    error: Option<String>,
    wanted_snapshot: bool,
    wanted_map: Option<SampleInput>,
}

impl Data {
    /// The real backend for `platform`. Nothing is started.
    pub(crate) fn new(platform: Platform) -> Self {
        Self::bare(sweeploom_disks::backend(platform), false)
    }

    /// The fake backend, snapshot ready at once.
    pub(crate) fn fake() -> Self {
        Self::with_backend(Box::new(sweeploom_disks::fake::FakeBackend::new()))
    }

    /// The fake backend, no threads ever.
    pub(crate) fn for_tests() -> Self {
        Self::fake()
    }

    /// A backend whose reads run inline, read once now: the fake backend, shared with a fake runner.
    pub(crate) fn with_backend(backend: Box<dyn DiskBackend>) -> Self {
        let mut data = Self::bare(backend, true);
        data.read_all();
        data
    }

    fn bare(backend: Box<dyn DiskBackend>, inline: bool) -> Self {
        Self {
            backend,
            inline,
            snapshot: None,
            health: HashMap::new(),
            maps: HashMap::new(),
            analyses: Vec::new(),
            error: None,
            wanted_snapshot: false,
            wanted_map: None,
        }
    }

    /// Snapshot, health of every disk and a map of every lettered volume, inline.
    fn read_all(&mut self) {
        match self.backend.snapshot() {
            Ok(snapshot) => {
                self.error = None;
                for disk in &snapshot.disks {
                    if let Ok(health) = self.backend.health(&disk.id) {
                        self.health.insert(disk.id.clone(), health);
                    }
                }
                self.snapshot = Some(snapshot);
            }
            Err(error) => self.error = Some(format!("Could not read disks: {error}")),
        }
        let volumes: Vec<VolumeId> = self
            .snapshot
            .iter()
            .flat_map(|snapshot| &snapshot.disks)
            .flat_map(|disk| &disk.partitions)
            .filter_map(|part| part.volume.as_ref())
            .filter(|volume| !volume.letters.is_empty())
            .map(|volume| volume.id.clone())
            .collect();
        for volume in volumes {
            self.place_inline(SampleInput {
                volume,
                roots: Vec::new(),
            });
        }
    }

    fn place_inline(&mut self, input: SampleInput) {
        let stop = std::sync::atomic::AtomicBool::new(false);
        if let Ok(map) = self.backend.place(&input, &stop, &mut |_, _| {}) {
            self.maps.insert(input.volume, map);
        }
    }

    /// The last good snapshot.
    pub(crate) fn snapshot(&self) -> Option<&DiskSnapshot> {
        self.snapshot.as_ref()
    }

    /// Health of one disk, once read.
    pub(crate) fn health(&self, disk: &DiskId) -> Option<&DiskHealth> {
        self.health.get(disk)
    }

    /// Placements merged with admin bins for one volume.
    pub(crate) fn map(&self, volume: &VolumeId) -> Option<&ClusterMap> {
        self.maps.get(volume)
    }

    /// The Analyze result for a disk, only while its fingerprint is current.
    pub(crate) fn analysis(&self, disk: &DiskId) -> Option<&Analysis> {
        let current = self
            .snapshot
            .as_ref()?
            .disks
            .iter()
            .find(|candidate| candidate.id.unique == disk.unique)
            .map(fingerprint::of_disk)?;
        self.analyses
            .iter()
            .find(|analysis| analysis.disk.unique == disk.unique && analysis.fingerprint == current)
    }

    /// What is running now. Stub: nothing runs in the background yet.
    pub(crate) fn job(&self) -> Option<JobProgress> {
        None
    }

    /// Why the last snapshot failed.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Queue a refresh (debounced 1 s once D1 lands). Inline with a fake backend.
    pub(crate) fn want_snapshot(&mut self) {
        if self.inline {
            self.read_all();
        } else {
            self.wanted_snapshot = true;
        }
    }

    /// Place files; replaces a running map job.
    pub(crate) fn want_map(&mut self, input: SampleInput) {
        if self.inline {
            self.place_inline(input);
        } else {
            self.wanted_map = Some(input);
        }
    }

    /// Stop the running map job.
    pub(crate) fn cancel_map(&mut self) {
        self.wanted_map = None;
    }

    /// Keep the result of an Analyze run, replacing an older one for the same disk.
    pub(crate) fn store_analysis(&mut self, analysis: Analysis) {
        self.analyses
            .retain(|old| old.disk.unique != analysis.disk.unique);
        self.analyses.push(analysis);
    }

    /// Drain job channels and run the auto-refresh rules. Stub: nothing to drain yet.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, visible: bool) {
        let _ = (ctx, visible);
    }

    /// The backend, for reads that do not go through the jobs.
    pub(crate) fn backend(&self) -> &dyn DiskBackend {
        self.backend.as_ref()
    }
}
