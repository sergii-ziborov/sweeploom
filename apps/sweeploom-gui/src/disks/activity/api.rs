//! The bodies behind the frozen functions of `disks::activity` that read history, plus the names of
//! disks. Everything here borrows the app and copies what it returns.

use std::path::Path;

use sweeploom_disks::Disk;

use super::series::{self, FLAG_NO_LOAD, Range, Rings};
use super::{ActivityNow, DiskNow, volumes};
use crate::app::SweepLoomApp;

/// The snapshot's disk for these rings: by unique id, else by disk number.
pub(super) fn disk_of<'a>(app: &'a SweepLoomApp, rings: &Rings) -> Option<&'a Disk> {
    let snapshot = app.disks.data.snapshot()?;
    snapshot
        .disks
        .iter()
        .find(|d| d.id.unique == rings.key)
        .or_else(|| {
            snapshot
                .disks
                .iter()
                .find(|d| Some(d.id.number) == rings.info.number)
        })
}

/// "Samsung SSD 990 PRO 1TB", or the device name until the snapshot knows the disk.
pub(super) fn label_of(app: &SweepLoomApp, rings: &Rings) -> String {
    disk_of(app, rings).map_or_else(|| rings.info.name.clone(), |d| d.model.clone())
}

/// "Disk 0 - C: D:" on Windows, "nvme0n1" where disks have no number.
pub(super) fn chip_label(app: &SweepLoomApp, rings: &Rings) -> String {
    let Some(number) = rings.info.number else {
        return rings.info.name.clone();
    };
    let letters: Vec<String> = disk_of(app, rings)
        .into_iter()
        .flat_map(|d| &d.partitions)
        .filter_map(|p| p.volume.as_ref())
        .flat_map(|v| &v.letters)
        .map(|c| format!("{c}:"))
        .collect();
    if letters.is_empty() {
        format!("Disk {number}")
    } else {
        format!("Disk {number} \u{b7} {}", letters.join(" "))
    }
}

/// Every disk now, from its newest live point.
pub(super) fn now(app: &SweepLoomApp) -> ActivityNow {
    let act = &app.disks.activity;
    let clock = act.clock();
    let mut newest = 0;
    let mut load: Vec<(&str, f64, f64)> = Vec::new();
    let disks: Vec<DiskNow> = act
        .series
        .iter()
        .filter_map(|rings| {
            let last = rings
                .fast
                .iter()
                .next_back()
                .or(rings.minute.iter().next_back())?;
            newest = newest.max(last.at);
            load.push((
                &rings.key,
                f64::from(last.requests),
                f64::from(last.resp_us),
            ));
            let secs = f64::from(last.secs.max(1));
            let spark = rings
                .fast
                .iter()
                .rev()
                .take(60)
                .map(|p| (p.read + p.write) as f32 / f32::from(p.secs.max(1)))
                .collect::<Vec<_>>();
            Some(DiskNow {
                key: rings.key.clone(),
                label: label_of(app, rings),
                read_bps: last.read as f64 / secs,
                write_bps: last.write as f64 / secs,
                busy_pct: (last.flags & FLAG_NO_LOAD == 0)
                    .then(|| f32::from(last.busy_permille) / 10.0),
                resp_ms: (last.requests > 0).then(|| last.resp_us as f32 / 1000.0),
                temp_c: rings.temp().map(|(t, _)| t),
                spark: spark.into_iter().rev().collect(),
            })
        })
        .collect();
    let picked = series::pick(&act.series, None);
    let (mut read_bps, mut write_bps, mut requests, mut waited) = (0.0, 0.0, 0.0, 0.0);
    for rings in picked {
        if let Some(d) = disks.iter().find(|d| d.key == rings.key) {
            read_bps += d.read_bps;
            write_bps += d.write_bps;
        }
        if let Some((_, n, us)) = load.iter().find(|l| l.0 == rings.key) {
            requests += n;
            waited += n * us;
        }
    }
    ActivityNow {
        stale: disks.is_empty() || clock.saturating_sub(newest) > 10,
        read_bps,
        write_bps,
        resp_ms: (requests > 0.0).then(|| (waited / requests / 1000.0) as f32),
        disks,
    }
}

/// `(unix seconds, read bytes/s, write bytes/s)` over the last `secs` seconds before the newest
/// point: one disk, or all of them added up. Up to two minutes reads the live points, up to two
/// days the minute points, beyond that the hour points.
pub(super) fn disk_series(
    app: &SweepLoomApp,
    disk: Option<&str>,
    secs: u32,
) -> Vec<(f64, Option<f32>, Option<f32>)> {
    let range = match secs {
        0..=120 => Range::Live,
        121..=172_800 => Range::Day,
        _ => Range::Week,
    };
    let picked = series::pick(&app.disks.activity.series, disk);
    let t1 = picked
        .iter()
        .filter_map(|r| r.ring(range).iter().next_back().map(|p| p.at))
        .max()
        .unwrap_or(0);
    series::rows(&picked, range, t1.saturating_sub(secs), t1)
        .into_iter()
        .map(|r| {
            let some = r.covered();
            (
                f64::from(r.at),
                some.then_some(r.read_bps as f32),
                some.then_some(r.write_bps as f32),
            )
        })
        .collect()
}

/// Used and total bytes of the volume mounted at `mount`, hourly over `days` days.
pub(super) fn volume_series(app: &SweepLoomApp, mount: &Path, days: u32) -> Vec<(f64, u64, u64)> {
    let act = &app.disks.activity;
    volumes::points(&act.volumes, mount, days, act.clock())
}
