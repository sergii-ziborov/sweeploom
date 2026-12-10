use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::*;
use crate::fake_data::{GIB, c_id, d_id, e_id};
use crate::model::{Extent, Media, PartKind};
use crate::model_more::HealthStatus;
use crate::model_ops::Target;

#[test]
fn snapshot_has_the_two_disks_of_the_spec() {
    let snapshot = FakeBackend::new().snapshot().unwrap();
    assert_eq!(snapshot.disks.len(), 2);
    let (ssd, hdd) = (&snapshot.disks[0], &snapshot.disks[1]);
    assert_eq!((ssd.media, hdd.media), (Media::Ssd, Media::Hdd));
    assert_eq!(ssd.size, 1_000_204_886_016);
    assert_eq!(hdd.size, 2_000_398_934_016);
    let kinds: Vec<_> = ssd.partitions.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            PartKind::Efi,
            PartKind::Msr,
            PartKind::Basic,
            PartKind::Recovery
        ]
    );
    assert!(ssd.free.is_empty(), "no sliver left on the SSD");
    let c = ssd.partitions[2].volume.as_ref().unwrap();
    assert_eq!(
        (c.letters.as_slice(), c.label.as_str()),
        (&['C'][..], "Windows")
    );
    assert_eq!(c.total - c.free, 612 * GIB);
    assert!(
        c.flags.boot && c.flags.pagefile && c.flags.hibernation && c.flags.app && c.flags.profile
    );
    let sizes: Vec<_> = hdd.partitions.iter().map(|p| p.extent.size / GIB).collect();
    assert_eq!(sizes, [0, 1200, 400]);
    assert_eq!(hdd.free.len(), 1);
    assert_eq!(hdd.free[0].size / GIB, 262);
    assert_eq!(snapshot.host.boot_volume, Some(c_id()));
    assert!(!snapshot.elevated);
}

#[test]
fn partitions_never_overlap_and_stay_inside_the_disk() {
    for disk in FakeBackend::new().snapshot().unwrap().disks {
        let mut end = 0;
        for part in &disk.partitions {
            assert!(part.extent.offset >= end, "{}", disk.model);
            end = part.extent.end();
        }
        assert!(end <= disk.size);
        for gap in &disk.free {
            assert!(gap.size >= 16 << 20);
            assert!(gap.end() <= disk.size);
        }
    }
}

#[test]
fn health_matches_the_spec_numbers() {
    let backend = FakeBackend::new();
    let snapshot = backend.snapshot().unwrap();
    let ssd = backend.health(&snapshot.disks[0].id).unwrap();
    assert_eq!(
        (ssd.status, ssd.temperature_c),
        (HealthStatus::Healthy, Some(41))
    );
    let nvme = ssd.nvme.unwrap();
    assert_eq!(
        (nvme.used_pct, nvme.spare_pct, nvme.power_on_hours),
        (6, 100, 3412)
    );
    assert_eq!((nvme.unsafe_shutdowns, nvme.media_errors), (17, 0));
    let written_tb = nvme.data_written_units as f64 * 512_000.0 / 1e12;
    assert!((written_tb - 48.2).abs() < 0.1, "{written_tb}");
    let hdd = backend.health(&snapshot.disks[1].id).unwrap();
    let counters = hdd.counters.unwrap();
    assert_eq!(counters.power_on_hours, Some(21_904));
    assert_eq!(counters.start_stop_cycles, Some(4_112));
    assert_eq!(counters.read_errors_uncorrected, Some(0));
    let pct: Vec<_> = hdd
        .optimize
        .iter()
        .map(|(id, s)| (id.clone(), s.fragmentation_pct))
        .collect();
    assert_eq!(pct, [(d_id(), Some(14)), (e_id(), Some(3))]);
    assert_eq!(hdd.optimize[0].1.fragmented_files, Some(1_204));
    let ghost = crate::model::DiskId {
        number: 9,
        unique: "x".into(),
    };
    assert_eq!(backend.health(&ghost), Err(DiskError::NotFound));
}

#[test]
fn placement_gives_d_bins_and_sixty_files_and_c_none() {
    let backend = FakeBackend::new();
    let stop = AtomicBool::new(false);
    let mut last = (0, 0);
    let input = |volume| SampleInput {
        volume,
        roots: Vec::new(),
    };
    let d = backend
        .place(&input(d_id()), &stop, &mut |done, total| {
            last = (done, total)
        })
        .unwrap();
    assert_eq!(last, (60, 60));
    assert_eq!(d.files.len(), 60);
    assert_eq!(d.files.iter().filter(|f| f.fragments > 8).count(), 9);
    assert_eq!(d.bins.as_ref().map(Vec::len), Some(crate::clusters::BINS));
    let c = backend
        .place(&input(c_id()), &stop, &mut |_, _| {})
        .unwrap();
    assert!(c.bins.is_none(), "a non-admin look has no bitmap");
    assert_eq!(
        backend.bitmap(&c_id()),
        Err(DiskError::Denied { admin_helps: true })
    );
    assert!(backend.bitmap(&d_id()).unwrap().bins.is_some());
}

#[test]
fn placement_stops_when_asked() {
    let backend = FakeBackend::new();
    let stop = AtomicBool::new(true);
    let input = SampleInput {
        volume: d_id(),
        roots: Vec::new(),
    };
    assert_eq!(
        backend.place(&input, &stop, &mut |_, _| {}),
        Err(DiskError::Cancelled)
    );
}

fn request(op: OpKind, snapshot_disk: &Disk, extent: Extent) -> OpRequest {
    OpRequest {
        v: 1,
        id: "0".repeat(32),
        op,
        target: Target {
            disk: snapshot_disk.id.clone(),
            extent,
            volume: None,
        },
        fingerprint: String::new(),
        token: String::new(),
        issued_ms: 0,
        pipe: String::new(),
        client_sid: String::new(),
        client_pid: 0,
    }
}

fn collect(handle: &OpHandle) -> Vec<OpEvent> {
    let mut events = Vec::new();
    while let Ok(event) = handle.events.recv_timeout(Duration::from_secs(5)) {
        let last = matches!(event, OpEvent::Done { .. });
        events.push(event);
        if last {
            break;
        }
    }
    events
}

#[test]
fn a_fake_delete_runs_the_phases_and_changes_the_next_snapshot() {
    let (backend, runner) = pair();
    let runner = runner.with_step(Duration::ZERO);
    let disk = backend.snapshot().unwrap().disks[1].clone();
    let e = disk.partitions[2].extent;
    let handle = runner.start(request(OpKind::Delete, &disk, e)).unwrap();
    let events = collect(&handle);
    assert!(matches!(events[0], OpEvent::Hello { .. }));
    let phases: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            OpEvent::Phase(phase) => Some(*phase),
            _ => None,
        })
        .collect();
    assert_eq!(
        phases,
        [Phase::Recheck, Phase::Lock, Phase::Run, Phase::Verify]
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, OpEvent::Progress { .. }))
            .count(),
        5
    );
    assert!(matches!(
        events.last(),
        Some(OpEvent::Done { ok: true, .. })
    ));
    assert_eq!(backend.snapshot().unwrap().disks[1].partitions.len(), 2);
}

#[test]
fn analyze_returns_an_analysis_and_a_vanished_target_fails_cleanly() {
    let (backend, runner) = pair();
    let runner = runner.with_step(Duration::ZERO);
    let disk = backend.snapshot().unwrap().disks[0].clone();
    let handle = runner
        .start(request(OpKind::Analyze, &disk, Extent::new(0, 0)))
        .unwrap();
    let Some(OpEvent::Done { ok, analysis, .. }) = collect(&handle).pop() else {
        panic!("no Done");
    };
    let analysis = analysis.expect("analysis");
    assert!(ok);
    assert!(analysis.bitmaps.iter().all(|(_, map)| map.bins.is_some()));
    assert!(
        analysis
            .supported
            .iter()
            .any(|(extent, _, _)| extent.size > 900 * GIB)
    );
    let handle = runner
        .start(request(OpKind::Delete, &disk, Extent::new(3, 3)))
        .unwrap();
    assert!(matches!(
        collect(&handle).pop(),
        Some(OpEvent::Done { ok: false, .. })
    ));
}

#[test]
fn cancel_ends_the_run_without_changing_anything() {
    let (backend, runner) = pair();
    let runner = runner.with_step(Duration::from_millis(30));
    let disk = backend.snapshot().unwrap().disks[1].clone();
    let e = disk.partitions[2].extent;
    let handle = runner.start(request(OpKind::Delete, &disk, e)).unwrap();
    handle.cancel.send(()).unwrap();
    let events = collect(&handle);
    assert!(matches!(
        events.last(),
        Some(OpEvent::Done { ok: false, .. })
    ));
    assert_eq!(backend.snapshot().unwrap().disks[1].partitions.len(), 3);
}
