//! `WinBackend`: the `DiskBackend` for Windows. Owner: D1.
//!
//! Snapshot and health come from the IOCTL readers, `place` from `sample` plus
//! `bitmap::file_runs`, `bitmap` only when this process is elevated. `place_with` is the pure
//! core of `place`, so its logic is tested on every OS with a fake run reader.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model::{DiskId, DiskSnapshot};
use crate::model_more::{ClusterMap, DiskHealth, Placement, Run, SampleInput, SpaceClass};
use crate::model_volume::VolumeId;
use crate::{DiskBackend, DiskError};

/// Total time `place` may take, walking and reading extents together.
pub const BUDGET: Duration = Duration::from_secs(10);
/// Runs stored per file; fragments past this are only counted.
pub const MAX_RUNS: usize = 512;

/// Reads disks with Win32 IOCTLs, no admin.
pub struct WinBackend;

/// Reads the extents of one file: runs and the fragment count.
pub type RunReader<'a> = &'a dyn Fn(&Path) -> Result<(Vec<Run>, u32), DiskError>;

/// Place `files` on a volume of `total` clusters of `cluster_bytes`. Files that cannot be read
/// are counted in `skipped`. Stops with what is placed when `expired()` says the budget is
/// gone, and with `Cancelled` when `stop` is set. `progress(done, total)` runs at most every
/// 100 ms, and always at the start and the end.
pub fn place_with(
    volume: &VolumeId,
    geometry: (u32, u64),
    files: &[(std::path::PathBuf, SpaceClass, u64)],
    runs_of: RunReader<'_>,
    stop: &AtomicBool,
    expired: &mut dyn FnMut() -> bool,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<ClusterMap, DiskError> {
    let total = files.len() as u32;
    let mut placed = Vec::new();
    let (mut sampled, mut skipped) = (0_u32, 0_u32);
    let mut last_report = Instant::now();
    progress(0, total);
    for (path, class, bytes) in files {
        if stop.load(Ordering::Relaxed) {
            return Err(DiskError::Cancelled);
        }
        if expired() {
            break;
        }
        sampled += 1;
        match runs_of(path) {
            Ok((runs, fragments)) => placed.push(Placement {
                path: path.clone(),
                bytes: *bytes,
                class: *class,
                runs,
                fragments,
            }),
            Err(_) => skipped += 1,
        }
        if last_report.elapsed() >= Duration::from_millis(100) {
            last_report = Instant::now();
            progress(sampled, total);
        }
    }
    progress(sampled, total);
    Ok(ClusterMap {
        volume: volume.clone(),
        total_clusters: geometry.1,
        cluster_bytes: geometry.0,
        bins: None,
        mft: None,
        files: placed,
        sampled,
        skipped,
        taken_ms: super::read::now_ms(),
    })
}

impl DiskBackend for WinBackend {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        let mut snapshot = super::read::snapshot()?;
        super::bitlocker::refresh_async(super::read::letters(&snapshot));
        super::read::apply_bitlocker(&mut snapshot, &super::bitlocker::cached());
        Ok(snapshot)
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        super::health::read(disk)
    }

    #[cfg(windows)]
    fn place(
        &self,
        input: &SampleInput,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        use super::{bitmap, volumes};
        let start = Instant::now();
        let geometry = volumes::geometry(&input.volume)
            .ok_or(DiskError::Unsupported("the volume has no cluster size"))?;
        let on_volume = SampleInput {
            volume: input.volume.clone(),
            roots: input
                .roots
                .iter()
                .filter(|(path, _, _)| {
                    volumes::volume_of_path(path).as_ref() == Some(&input.volume)
                })
                .cloned()
                .collect(),
        };
        let mut expired = || start.elapsed() > BUDGET;
        let files = crate::sample::collect_with(&on_volume, stop, &mut expired);
        place_with(
            &input.volume,
            geometry,
            &files,
            &|path| bitmap::file_runs(path, MAX_RUNS),
            stop,
            &mut expired,
            progress,
        )
    }

    #[cfg(not(windows))]
    fn place(
        &self,
        _input: &SampleInput,
        _stop: &AtomicBool,
        _progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        Err(DiskError::Unsupported("Windows only"))
    }

    fn bitmap(&self, volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        super::bitmap::volume_bitmap(volume, crate::clusters::BINS)
    }
}
