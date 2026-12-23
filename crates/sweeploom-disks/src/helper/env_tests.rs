//! The environment of every template is exact: each operation gets the prologue's
//! variables and its own, and nothing else reaches PowerShell.

use super::execute::env_for;
use super::*;
use crate::fake::FakeBackend;
use crate::fake_data::{GIB, NOW_MS, e_id};
use crate::model::{DiskSnapshot, Extent};
use crate::model_ops::{FsChoice, OpKind, OptimizeMode, RepairMode, Target};
use crate::{DiskBackend, fingerprint};

const DISK: [&str; 4] = ["SL_DISK", "SL_DISK_ID", "SL_DISK_SIZE", "SL_STYLE"];
const PART: [&str; 6] = [
    "SL_DISK",
    "SL_DISK_ID",
    "SL_DISK_SIZE",
    "SL_STYLE",
    "SL_OFFSET",
    "SL_SIZE",
];

fn snap() -> DiskSnapshot {
    FakeBackend::new().snapshot().unwrap()
}

/// The sorted variable names `decide` + `env_for` give `op` on E: (or in the free gap).
fn keys(snap: &DiskSnapshot, op: OpKind, token: &str) -> Vec<&'static str> {
    let disk = if matches!(op, OpKind::Clone { .. }) {
        &snap.disks[0]
    } else {
        &snap.disks[1]
    };
    let target = match &op {
        OpKind::NewVolume { .. } => Target {
            disk: disk.id.clone(),
            extent: disk.free[0],
            volume: None,
        },
        OpKind::Analyze | OpKind::Clone { .. } => Target {
            disk: disk.id.clone(),
            extent: Extent::new(0, 0),
            volume: None,
        },
        _ => {
            let part = disk
                .partitions
                .iter()
                .find(|p| p.volume.as_ref().is_some_and(|v| v.id == e_id()))
                .expect("E:");
            Target {
                disk: disk.id.clone(),
                extent: part.extent,
                volume: Some(e_id()),
            }
        }
    };
    let id = "0123456789abcdef0123456789abcdef".to_owned();
    let request = OpRequest {
        v: 1,
        pipe: protocol::pipe_name(&id),
        id,
        op,
        target,
        fingerprint: fingerprint::of_disk(disk),
        token: token.to_owned(),
        issued_ms: NOW_MS,
        client_sid: "S-1-5-21-1-2-3-1001".into(),
        client_pid: 7,
    };
    let prepared = decide(&request, snap, NOW_MS, None).expect("decide");
    let mut keys: Vec<&'static str> = env_for(&prepared).into_iter().map(|(k, _)| k).collect();
    keys.sort_unstable();
    keys
}

fn with(base: &[&'static str], extra: &[&'static str]) -> Vec<&'static str> {
    let mut all: Vec<&'static str> = base.iter().chain(extra).copied().collect();
    all.sort_unstable();
    all
}

#[test]
fn every_operation_gets_exactly_its_variables() {
    let snap = snap();
    let gap = snap.disks[1].free[0];
    let cases: Vec<(OpKind, &str, Vec<&'static str>)> = vec![
        (OpKind::Check, "", with(&PART, &[])),
        (
            OpKind::Repair {
                mode: RepairMode::SpotFix,
            },
            "",
            with(&PART, &["SL_MODE"]),
        ),
        (
            OpKind::Optimize {
                mode: OptimizeMode::Defrag,
            },
            "",
            with(&PART, &["SL_MODE"]),
        ),
        (
            OpKind::Format {
                fs: FsChoice::Ntfs,
                label: "Archive".into(),
                quick: true,
                unit: Some(4096),
            },
            "E:",
            with(&PART, &["SL_FS", "SL_LABEL", "SL_FULL", "SL_UNIT"]),
        ),
        (OpKind::Delete, "E:", with(&PART, &[])),
        (
            OpKind::NewVolume {
                extent: Extent::new(gap.offset, 10 * GIB),
                fs: FsChoice::ExFat,
                label: "New".into(),
                letter: Some('F'),
            },
            "",
            with(&PART, &["SL_FS", "SL_LABEL", "SL_FULL", "SL_LETTER"]),
        ),
        (
            OpKind::Resize {
                new_size: 380 * GIB,
            },
            "",
            with(&PART, &["SL_NEW_SIZE"]),
        ),
        (
            OpKind::SetLetter { letter: Some('F') },
            "",
            with(&PART, &["SL_LETTER"]),
        ),
        (OpKind::SetLetter { letter: None }, "", with(&PART, &[])),
        (
            OpKind::SetLabel {
                label: "Media".into(),
            },
            "",
            with(&PART, &["SL_LABEL"]),
        ),
        (OpKind::Analyze, "", with(&DISK, &[])),
        (
            OpKind::Clone {
                destination: Some(snap.disks[1].id.clone()),
            },
            "DISK 1",
            with(
                &DISK,
                &["SL_DEST", "SL_DEST_ID", "SL_DEST_SIZE", "SL_DEST_STYLE"],
            ),
        ),
    ];
    for (op, token, want) in cases {
        let shown = format!("{op:?}");
        assert_eq!(keys(&snap, op, token), want, "{shown}");
    }
}

#[test]
fn a_restart_check_passes_the_letter_of_the_volume() {
    let snap = snap();
    let got = keys(
        &snap,
        OpKind::Repair {
            mode: RepairMode::AtRestart,
        },
        "",
    );
    assert_eq!(got, with(&PART, &["SL_MODE", "SL_LETTER"]));
}
