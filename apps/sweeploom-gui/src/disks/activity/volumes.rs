//! Used space of each volume over 90 days: recording, reading back, the scan marks and the fake set.
//!
//! `app_metrics::tick` hands every fresh volume list to `on_volumes`. A volume gets a point when
//! none was recorded for an hour, or at once when its used bytes moved by more than 1 % of its size.

use std::path::{Path, PathBuf};

use sweeploom_disks::activity::VolumePoint;
use sweeploom_history::ringfile::Ring;

use super::store::{Store, VOLUME_CAP};

/// Seconds between two points of a volume that is not changing.
const EVERY_S: u32 = 3600;
/// A change of this share of the volume's size is recorded at once.
const JUMP: f64 = 0.01;

/// One volume's hour ring.
pub(super) struct VolSeries {
    /// Mount point, such as `C:\`.
    pub mount: String,
    /// Points, oldest first.
    pub ring: Ring<VolumePoint>,
    /// Changed since the last write.
    pub dirty: bool,
}

/// Fold a fresh `(mount, total, available)` list into the series. `now_ms` is wall time.
pub(super) fn record(
    series: &mut Vec<VolSeries>,
    store: Option<&Store>,
    volumes: &[(PathBuf, u64, u64)],
    now_ms: u64,
) {
    let now = u32::try_from(now_ms / 1000).unwrap_or(u32::MAX);
    for (path, total, available) in volumes.iter().filter(|(_, total, _)| *total > 0) {
        let mount = path.to_string_lossy().into_owned();
        let used = total.saturating_sub(*available);
        let index = series
            .iter()
            .position(|s| s.mount == mount)
            .unwrap_or_else(|| {
                let ring = store.map_or_else(|| Ring::new(VOLUME_CAP), |s| s.load_volume(&mount));
                series.push(VolSeries {
                    mount: mount.clone(),
                    ring,
                    dirty: false,
                });
                series.len() - 1
            });
        let entry = &mut series[index];
        let due = entry.ring.iter().next_back().is_none_or(|last| {
            now < last.at
                || now - last.at >= EVERY_S
                || used.abs_diff(last.used) as f64 > JUMP * *total as f64
        });
        if due {
            entry.ring.push(VolumePoint {
                at: now,
                used,
                total: *total,
            });
            entry.dirty = true;
        }
    }
}

/// Write every series that changed.
pub(super) fn save(series: &mut [VolSeries], store: &Store) {
    for entry in series.iter_mut().filter(|s| s.dirty) {
        if store.save_volume(&entry.mount, &entry.ring).is_ok() {
            entry.dirty = false;
        }
    }
}

/// `(unix seconds, used, total)` of the volume at `mount` for the last `days` days ending at `now`.
pub(super) fn points(
    series: &[VolSeries],
    mount: &Path,
    days: u32,
    now: u32,
) -> Vec<(f64, u64, u64)> {
    let from = now.saturating_sub(days.saturating_mul(86_400));
    let wanted = mount.to_string_lossy();
    series
        .iter()
        .filter(|s| same_mount(&s.mount, &wanted))
        .flat_map(|s| s.ring.since(from))
        .filter(|p| p.at <= now)
        .map(|p| (f64::from(p.at), p.used, p.total))
        .collect()
}

/// `C:\` and `c:` name the same volume; other mounts compare as written.
pub(super) fn same_mount(a: &str, b: &str) -> bool {
    let trim = |s: &str| s.trim_end_matches(['\\', '/']).to_lowercase();
    trim(a) == trim(b)
}

/// 90 days of hourly points for C:, D: and E: of the fake machine, ending at `now`. C: grows about
/// 0.9 GiB a day with a little noise, so its forecast shows; D: and E: hardly move.
pub(super) fn fake(now: u32) -> Vec<VolSeries> {
    const GIB: u64 = 1 << 30;
    let plan: [(&str, u64, u64, f64); 3] = [
        ("C:\\", 930, 610, 0.9),
        ("D:\\", 1_800, 1_104, 0.05),
        ("E:\\", 3_700, 2_410, 0.2),
    ];
    plan.iter()
        .map(|(mount, total, used_now, per_day)| {
            let mut ring = Ring::new(VOLUME_CAP);
            for hour in (0..2160_u32).rev() {
                let days_back = f64::from(hour) / 24.0;
                let wobble = f64::from((hour.wrapping_mul(2_654_435_761) >> 7) % 1000) / 1000.0;
                let used = (*used_now as f64 - per_day * days_back + wobble * 0.6).max(1.0);
                ring.push(VolumePoint {
                    at: now - hour * 3600,
                    used: (used * GIB as f64) as u64,
                    total: total * GIB,
                });
            }
            VolSeries {
                mount: (*mount).to_owned(),
                ring,
                dirty: false,
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "volumes_tests.rs"]
mod tests;
