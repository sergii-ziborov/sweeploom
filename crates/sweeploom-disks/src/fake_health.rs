//! Fake health, optimize statistics and a fake Analyze result.

use crate::fake_data::{GIB, NOW_MS, c_id, d_id, e_id};
use crate::model::{Disk, DiskId, Extent};
use crate::model_more::{
    Analysis, ClusterMap, Counters, DiskHealth, HealthStatus, NvmeHealth, OptimizeStats,
};
use crate::model_volume::{BitLocker, FsKind};

/// Health of a fake disk, by number. `None` for a disk that does not exist.
#[must_use]
pub fn health(disk: &DiskId) -> Option<DiskHealth> {
    let blank = |temp: i16, warn: i16, crit: i16| DiskHealth {
        disk: disk.clone(),
        status: HealthStatus::Healthy,
        reasons: Vec::new(),
        temperature_c: Some(temp),
        temperature_warn_c: Some(warn),
        temperature_crit_c: Some(crit),
        nvme: None,
        counters: None,
        optimize: Vec::new(),
        trim_enabled_os: Some(true),
    };
    match disk.number {
        0 => Some(DiskHealth {
            nvme: Some(NvmeHealth {
                critical_warning: 0,
                temperature_k: 314,
                spare_pct: 100,
                spare_threshold_pct: 10,
                used_pct: 6,
                data_read_units: 61_250_000,
                data_written_units: 94_140_625,
                power_on_hours: 3412,
                power_cycles: 612,
                unsafe_shutdowns: 17,
                media_errors: 0,
                error_log_entries: 0,
            }),
            optimize: vec![(c_id(), stats(38, 120_422, 3))],
            ..blank(41, 78, 88)
        }),
        1 => Some(DiskHealth {
            counters: Some(Counters {
                temperature_max_c: Some(44),
                power_on_hours: Some(21_904),
                wear_pct: None,
                read_errors_corrected: Some(0),
                read_errors_uncorrected: Some(0),
                write_errors_corrected: Some(0),
                write_errors_uncorrected: Some(0),
                start_stop_cycles: Some(4_112),
                load_unload_cycles: Some(8_021),
            }),
            optimize: vec![(d_id(), stats(14, 1_204, 6)), (e_id(), stats(3, 96, 20))],
            ..blank(36, 60, 70)
        }),
        _ => None,
    }
}

fn stats(pct: u8, fragmented: u64, days_ago: u64) -> OptimizeStats {
    let day = 86_400_000;
    OptimizeStats {
        last_run_ms: Some(NOW_MS - days_ago * day),
        last_full_ms: Some(NOW_MS - (days_ago + 30) * day),
        fragmentation_pct: Some(pct),
        fragmented_files: Some(fragmented),
        movable_files: Some(fragmented * 40),
    }
}

/// A fake Analyze result for `disk`: bitmaps for its volumes, exact resize limits.
#[must_use]
pub fn analysis(disk: &Disk, fingerprint: &str) -> Analysis {
    let volumes = disk.partitions.iter().filter_map(|p| p.volume.as_ref());
    let bitmaps = volumes
        .map(|volume| {
            let total = volume.total / u64::from(volume.cluster.max(1));
            let map = ClusterMap {
                volume: volume.id.clone(),
                total_clusters: total,
                cluster_bytes: volume.cluster,
                bins: Some(crate::fake_map::bins(total, volume.free, volume.total)),
                mft: Some(Extent::new(total / 40, total / 400)),
                files: Vec::new(),
                sampled: 0,
                skipped: 0,
                taken_ms: NOW_MS,
            };
            (volume.id.clone(), map)
        })
        .collect();
    Analysis {
        disk: disk.id.clone(),
        fingerprint: fingerprint.to_owned(),
        bitmaps,
        nvme: health(&disk.id).and_then(|h| h.nvme),
        counters: health(&disk.id).and_then(|h| h.counters),
        bitlocker: disk
            .partitions
            .iter()
            .filter_map(|p| p.volume.as_ref().map(|v| (v.id.clone(), BitLocker::Off)))
            .collect(),
        dirty: disk
            .partitions
            .iter()
            .filter_map(|p| p.volume.as_ref().map(|v| (v.id.clone(), false)))
            .collect(),
        supported: disk
            .partitions
            .iter()
            .filter(|p| p.volume.as_ref().is_some_and(|v| v.fs == FsKind::Ntfs))
            .map(|p| {
                let used = p.volume.as_ref().map_or(0, |v| v.total - v.free);
                (p.extent, used + GIB, p.extent.size)
            })
            .collect(),
    }
}
