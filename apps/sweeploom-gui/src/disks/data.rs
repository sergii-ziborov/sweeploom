//! Reads and jobs behind the Disks screen. Owner: D1. The API below is frozen (Disks P0).
//!
//! A fake backend reads inline: tests and shots see data at once and no thread starts. A real
//! backend runs the snapshot (then health) and the map of one volume on job threads (`jobs`);
//! `poll` drains their channels once a frame and runs the refresh rules of section 9.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_disks::{
    Analysis, ClusterMap, DiskBackend, DiskHealth, DiskId, DiskSnapshot, Platform, SampleInput,
    VolumeId, fingerprint,
};

pub(crate) use super::jobs::JobProgress;
use super::jobs::{self, AUTO_REFRESH, DEBOUNCE, MapMsg, Running, SnapMsg};

/// Snapshot, health, maps and analyses, and the jobs that fill them.
pub(crate) struct Data {
    pub(super) backend: Arc<dyn DiskBackend>,
    /// Reads run inline (fake backend): no thread, no timer.
    pub(super) inline: bool,
    pub(super) snapshot: Option<DiskSnapshot>,
    pub(super) health: HashMap<DiskId, DiskHealth>,
    pub(super) maps: HashMap<VolumeId, ClusterMap>,
    pub(super) analyses: Vec<Analysis>,
    pub(super) error: Option<String>,
    pub(super) map_error: Option<String>,
    pub(super) wanted_snapshot: bool,
    pub(super) snapshot_job: Option<Running<SnapMsg>>,
    pub(super) map_job: Option<(Running<MapMsg>, VolumeId, (u32, u32))>,
    pub(super) last_start: Option<Instant>,
    pub(super) last_auto: Instant,
    pub(super) follow_up: Option<Instant>,
    pub(super) followed_up: bool,
}

impl Data {
    /// The real backend for `platform`. Nothing is started.
    pub(crate) fn new(platform: Platform) -> Self {
        Self::threaded(sweeploom_disks::backend(platform))
    }

    /// The fake backend, snapshot ready at once.
    pub(crate) fn fake() -> Self {
        Self::with_backend(Box::new(sweeploom_disks::fake::FakeBackend::new()))
    }

    /// The fake backend, no threads ever.
    pub(crate) fn for_tests() -> Self {
        Self::fake()
    }

    /// A backend whose reads run inline, read once now.
    pub(crate) fn with_backend(backend: Box<dyn DiskBackend>) -> Self {
        let mut data = Self::bare(backend, true);
        data.read_all();
        data
    }

    /// A backend whose reads run on job threads. Nothing is started until the first request.
    pub(super) fn threaded(backend: Box<dyn DiskBackend>) -> Self {
        Self::bare(backend, false)
    }

    fn bare(backend: Box<dyn DiskBackend>, inline: bool) -> Self {
        Self {
            backend: Arc::from(backend),
            inline,
            snapshot: None,
            health: HashMap::new(),
            maps: HashMap::new(),
            analyses: Vec::new(),
            error: None,
            map_error: None,
            wanted_snapshot: false,
            snapshot_job: None,
            map_job: None,
            last_start: None,
            last_auto: Instant::now(),
            follow_up: None,
            followed_up: false,
        }
    }

    /// Snapshot, health of every disk and a map of every lettered volume, inline.
    fn read_all(&mut self) {
        match self.backend.snapshot() {
            Ok(snapshot) => {
                self.error = None;
                for disk in &snapshot.disks {
                    if let Ok(health) = self.backend.health(&disk.id) {
                        self.store_health(health);
                    }
                }
                self.accept(snapshot);
            }
            Err(error) => self.error = Some(format!("Could not read disks: {error}")),
        }
        for volume in jobs::lettered_volumes(self.snapshot.as_ref()) {
            let input = SampleInput {
                volume,
                roots: Vec::new(),
            };
            self.place_inline(input);
        }
    }

    fn place_inline(&mut self, input: SampleInput) {
        let stop = std::sync::atomic::AtomicBool::new(false);
        if let Ok(map) = self.backend.place(&input, &stop, &mut |_, _| {}) {
            self.maps.insert(input.volume, map);
        }
    }

    /// Keep a new snapshot: forget what belonged to disks and volumes that are gone, and the
    /// admin-only parts of analyses whose layout changed.
    pub(super) fn accept(&mut self, snapshot: DiskSnapshot) {
        self.health
            .retain(|id, _| snapshot.disks.iter().any(|disk| disk.id == *id));
        let present: Vec<VolumeId> = snapshot
            .disks
            .iter()
            .flat_map(|disk| &disk.partitions)
            .filter_map(|part| part.volume.as_ref().map(|volume| volume.id.clone()))
            .collect();
        self.maps.retain(|volume, _| present.contains(volume));
        let stale: Vec<Analysis> = self
            .analyses
            .iter()
            .filter(|analysis| {
                !snapshot.disks.iter().any(|disk| {
                    disk.id.unique == analysis.disk.unique
                        && fingerprint::of_disk(disk) == analysis.fingerprint
                })
            })
            .cloned()
            .collect();
        for analysis in &stale {
            let volumes: Vec<VolumeId> =
                analysis.bitmaps.iter().map(|(id, _)| id.clone()).collect();
            jobs::drop_bitmaps(&mut self.maps, &volumes);
        }
        self.analyses.retain(|analysis| !stale.contains(analysis));
        self.snapshot = Some(snapshot);
    }

    /// The last good snapshot.
    pub(crate) fn snapshot(&self) -> Option<&DiskSnapshot> {
        self.snapshot.as_ref()
    }

    /// Health of one disk, once read.
    pub(crate) fn health(&self, disk: &DiskId) -> Option<&DiskHealth> {
        self.health.get(disk)
    }

    /// Keep a fresh read, filling only gaps from the current admin analysis.
    pub(super) fn store_health(&mut self, health: DiskHealth) {
        let id = health.disk.clone();
        self.health.insert(id.clone(), health);
        if let Some(analysis) = self.analysis(&id).cloned() {
            self.apply_analysis_health(&analysis, true);
        }
    }

    fn apply_analysis_health(&mut self, analysis: &Analysis, only_missing: bool) {
        let Some(previous) = self.health.get(&analysis.disk).cloned() else {
            return;
        };
        let nvme = if only_missing {
            previous.nvme.clone().or_else(|| analysis.nvme.clone())
        } else {
            analysis.nvme.clone().or(previous.nvme.clone())
        };
        let counters = if only_missing {
            previous
                .counters
                .clone()
                .or_else(|| analysis.counters.clone())
        } else {
            analysis.counters.clone().or(previous.counters.clone())
        };
        let temperature = sweeploom_disks::win::health::Temperature {
            current: previous.temperature_c,
            warning: previous.temperature_warn_c,
            critical: previous.temperature_crit_c,
        };
        let mut merged = sweeploom_disks::win::health::compose(
            &analysis.disk,
            Some(temperature),
            nvme,
            previous.optimize,
            previous.trim_enabled_os,
        );
        merged.counters = counters;
        let (status, reasons) = sweeploom_disks::win::health::assess(
            merged.nvme.as_ref(),
            merged.temperature_c,
            merged.temperature_warn_c,
            merged.counters.as_ref(),
        );
        merged.status = status;
        merged.reasons = reasons;
        self.health.insert(analysis.disk.clone(), merged);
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

    /// What is running now: the map job, else the snapshot job.
    pub(crate) fn job(&self) -> Option<JobProgress> {
        if let Some((_, _, (done, total))) = &self.map_job {
            return Some(JobProgress {
                label: "Placing files".to_owned(),
                done: *done,
                total: *total,
                cancellable: true,
            });
        }
        self.snapshot_job.as_ref().map(|_| JobProgress {
            label: "Reading disks".to_owned(),
            done: 0,
            total: 0,
            cancellable: false,
        })
    }

    /// Why the last snapshot failed.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Why the last map job failed (not a single unreadable file: those are counted).
    pub(crate) fn map_error(&self) -> Option<&str> {
        self.map_error.as_deref()
    }

    /// Queue a refresh, started at most once a second. A read that began under a second ago
    /// already answers it. Inline with a fake backend.
    pub(crate) fn want_snapshot(&mut self) {
        if self.inline {
            self.read_all();
        } else if !self
            .snapshot_job
            .as_ref()
            .is_some_and(|job| job.started.elapsed() < DEBOUNCE)
        {
            self.wanted_snapshot = true;
        }
    }

    /// Place files; replaces a running map job.
    pub(crate) fn want_map(&mut self, input: SampleInput) {
        if self.inline {
            self.place_inline(input);
            return;
        }
        self.cancel_map();
        self.map_error = None;
        let elevated = self.snapshot.as_ref().is_some_and(|s| s.elevated);
        let volume = input.volume.clone();
        let job = jobs::spawn_map(Arc::clone(&self.backend), input, elevated);
        self.map_job = Some((job, volume, (0, 0)));
    }

    /// Stop the running map job.
    pub(crate) fn cancel_map(&mut self) {
        if let Some((job, _, _)) = self.map_job.take() {
            job.cancel();
        }
    }

    /// Keep the result of an Analyze run, replacing an older one for the same disk, and merge
    /// its bitmaps into the maps.
    pub(crate) fn store_analysis(&mut self, analysis: Analysis) {
        self.analyses
            .retain(|old| old.disk.unique != analysis.disk.unique);
        jobs::merge_analysis(&mut self.maps, &analysis);
        self.apply_analysis_health(&analysis, false);
        self.analyses.push(analysis);
    }

    /// The backend, for reads that do not go through the jobs.
    pub(crate) fn backend(&self) -> &dyn DiskBackend {
        self.backend.as_ref()
    }

    /// Drain job channels and run the refresh rules: a queued refresh once the debounce has
    /// passed, one every 15 s while visible and focused, and one BitLocker follow-up read.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, visible: bool) {
        if self.inline {
            return;
        }
        self.drain_snapshot();
        self.drain_map();
        let focused = ctx.input(|input| input.focused);
        if visible && focused && self.last_auto.elapsed() >= AUTO_REFRESH {
            self.last_auto = Instant::now();
            self.wanted_snapshot = true;
        }
        if self.follow_up.is_some_and(|at| at <= Instant::now()) {
            self.follow_up = None;
            self.wanted_snapshot = true;
        }
        if self.wanted_snapshot && self.snapshot_job.is_none() {
            let wait = self
                .last_start
                .map_or(Duration::ZERO, |at| DEBOUNCE.saturating_sub(at.elapsed()));
            if wait.is_zero() {
                self.wanted_snapshot = false;
                self.last_start = Some(Instant::now());
                self.snapshot_job = Some(jobs::spawn_snapshot(Arc::clone(&self.backend)));
            } else {
                ctx.request_repaint_after(wait);
            }
        }
        if self.snapshot_job.is_some() || self.map_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if let Some(at) = self.follow_up {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
    }

    /// Move every clock back, so tests need not wait for the debounce and refresh timers.
    #[cfg(test)]
    pub(super) fn backdate(&mut self, by: Duration) {
        let back = |at: Instant| at.checked_sub(by).unwrap_or(at);
        self.last_start = self.last_start.map(back);
        self.last_auto = back(self.last_auto);
        self.follow_up = self.follow_up.map(back);
    }
}
