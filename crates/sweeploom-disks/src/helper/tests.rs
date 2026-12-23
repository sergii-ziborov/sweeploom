//! The helper's own decision, its environment, expected effects and texts.

use super::execute::{
    clone_progress, done_text, env_for, expected, failure_text, failure_text_for, run_line,
    timeout_for,
};
use super::*;
use crate::fake::FakeBackend;
use crate::fake_data::{GIB, NOW_MS, c_id, d_id, e_id};
use crate::model::{Disk, DiskSnapshot, Extent};
use crate::model_ops::{FsChoice, OpKind, Rule, Target};
use crate::model_volume::VolumeId;
use crate::{DiskBackend, DiskError, fingerprint};

fn snap() -> DiskSnapshot {
    FakeBackend::new().snapshot().unwrap()
}

fn index_of(disk: &Disk, volume: &VolumeId) -> usize {
    disk.partitions
        .iter()
        .position(|p| p.volume.as_ref().is_some_and(|v| &v.id == volume))
        .expect("volume")
}

fn request_on(snap: &DiskSnapshot, volume: &VolumeId, op: OpKind, token: &str) -> OpRequest {
    let disk = snap
        .disks
        .iter()
        .find(|d| {
            d.partitions
                .iter()
                .any(|p| p.volume.as_ref().is_some_and(|v| &v.id == volume))
        })
        .expect("disk");
    let part = &disk.partitions[index_of(disk, volume)];
    let id = "0123456789abcdef0123456789abcdef".to_owned();
    OpRequest {
        v: 1,
        pipe: protocol::pipe_name(&id),
        id,
        op,
        target: Target {
            disk: disk.id.clone(),
            extent: part.extent,
            volume: Some(volume.clone()),
        },
        fingerprint: fingerprint::of_disk(disk),
        token: token.to_owned(),
        issued_ms: NOW_MS,
        client_sid: "S-1-5-21-1-2-3-1001".into(),
        client_pid: 4242,
    }
}

fn format_e() -> OpKind {
    OpKind::Format {
        fs: FsChoice::ExFat,
        label: "Media".into(),
        quick: true,
        unit: None,
    }
}

#[test]
fn only_the_flag_turns_the_program_into_the_helper() {
    let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(run_from_args(args(&["app.exe"])), None);
    assert_eq!(run_from_args(args(&["app.exe", "--minimized"])), None);
    assert_eq!(
        run_from_args(args(&["app.exe", "--disk-op", "abc"])),
        Some(2)
    );
    assert_eq!(run_from_args(args(&["app.exe", "--disk-op"])), Some(2));
    assert_eq!(
        argument_of(&args(&["a", "--disk-op", "xyz"])),
        Some("xyz".into())
    );
}

#[test]
fn a_fresh_request_is_accepted_and_a_stale_one_refused() {
    let snap = snap();
    let request = request_on(&snap, &e_id(), format_e(), "E:");
    let text = protocol::encode_request(&request).unwrap();
    assert_eq!(accept(&text, NOW_MS + 1_000), Ok(request));
    assert_eq!(accept(&text, NOW_MS + 121_000), Err(exit::MALFORMED));
    assert_eq!(accept("!!", NOW_MS), Err(exit::MALFORMED));
}

#[test]
fn decide_passes_a_matching_request_and_names_the_target() {
    let snap = snap();
    let request = request_on(&snap, &e_id(), format_e(), " e: ");
    let prepared = decide(&request, &snap, NOW_MS, None).unwrap();
    assert_eq!(prepared.disk.id.number, 1);
    assert_eq!(
        prepared.part.as_ref().map(|p| p.extent),
        Some(request.target.extent)
    );
    assert_eq!(prepared.disks.len(), 2);
}

#[test]
fn decide_refuses_changed_layouts_tokens_rules_and_age() {
    let snap = snap();
    let good = request_on(&snap, &e_id(), format_e(), "E:");
    let rule = |request: &OpRequest| decide(request, &snap, NOW_MS, None).unwrap_err().rule;

    let mut moved = good.clone();
    moved.fingerprint = "0000000000000000".into();
    assert_eq!(rule(&moved), Rule::LayoutChanged);
    assert_eq!(
        exit_for(&decide(&moved, &snap, NOW_MS, None).unwrap_err()),
        4
    );

    let mut gone = good.clone();
    gone.target.disk.unique = "ffffffff-0000-0000-0000-000000000000".into();
    assert_eq!(rule(&gone), Rule::LayoutChanged);

    let mut shifted = good.clone();
    shifted.target.extent = Extent::new(shifted.target.extent.offset + GIB, GIB);
    assert_eq!(rule(&shifted), Rule::LayoutChanged);

    let mut typed = good.clone();
    typed.token = "D:".into();
    assert_eq!(rule(&typed), Rule::BadToken);

    let c = request_on(&snap, &c_id(), OpKind::Delete, "C:");
    assert_eq!(rule(&c), Rule::Boot);
    assert_eq!(exit_for(&decide(&c, &snap, NOW_MS, None).unwrap_err()), 3);

    let mut stale = good.clone();
    stale.issued_ms = NOW_MS - 200_000;
    assert_eq!(rule(&stale), Rule::Unsupported);

    let mut bad_label = good;
    bad_label.op = OpKind::Format {
        fs: FsChoice::ExFat,
        label: "a*b".into(),
        quick: true,
        unit: None,
    };
    // The request format itself refuses the label, before any plan.
    assert_eq!(rule(&bad_label), Rule::Unsupported);
}

#[test]
fn decide_checks_resize_bounds_and_analyze_needs_no_token() {
    let snap = snap();
    let tiny = request_on(&snap, &e_id(), OpKind::Resize { new_size: GIB }, "E:");
    assert_eq!(
        decide(&tiny, &snap, NOW_MS, None).unwrap_err().rule,
        Rule::OutOfBounds
    );
    let fine = request_on(
        &snap,
        &e_id(),
        OpKind::Resize {
            new_size: 380 * GIB,
        },
        "E:",
    );
    assert!(decide(&fine, &snap, NOW_MS, None).is_ok());

    let mut analyze = request_on(&snap, &d_id(), OpKind::Analyze, "");
    analyze.target.extent = Extent::new(0, 0);
    analyze.target.volume = None;
    let prepared = decide(&analyze, &snap, NOW_MS, None).unwrap();
    assert!(prepared.part.is_none());
}

#[test]
fn the_environment_holds_only_validated_sl_values() {
    let snap = snap();
    let request = request_on(&snap, &e_id(), format_e(), "E:");
    let prepared = decide(&request, &snap, NOW_MS, None).unwrap();
    let env = env_for(&prepared);
    let get = |key: &str| env.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str());
    assert!(env.iter().all(|(k, _)| k.starts_with("SL_")));
    assert_eq!(get("SL_DISK"), Some("1"));
    assert_eq!(get("SL_STYLE"), Some("gpt"));
    assert_eq!(get("SL_FS"), Some("exFAT"));
    assert_eq!(get("SL_LABEL"), Some("Media"));
    assert_eq!(get("SL_FULL"), Some("0"));
    assert_eq!(get("SL_UNIT"), None);
    assert_eq!(
        get("SL_OFFSET"),
        Some(request.target.extent.offset.to_string().as_str())
    );
    assert_eq!(timeout_for(&prepared.request.op).as_secs(), 600);
}

#[test]
fn clone_is_prepared_without_a_partition_and_reports_real_bytes() {
    let snap = snap();
    let op = OpKind::Clone {
        destination: Some(snap.disks[1].id.clone()),
    };
    let mut request = request_on(&snap, &c_id(), op, "DISK 1");
    request.target.extent = Extent::new(0, 0);
    request.target.volume = None;
    let prepared = decide(&request, &snap, NOW_MS, None).unwrap();
    assert!(prepared.part.is_none());
    assert!(crate::plan::cancellable(&prepared.request.op));
    assert_eq!(timeout_for(&prepared.request.op).as_secs(), 24 * 60 * 60);

    let env = env_for(&prepared);
    let get = |key: &str| env.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str());
    assert_eq!(get("SL_DISK"), Some("0"));
    assert_eq!(get("SL_DEST"), Some("1"));
    assert_eq!(get("SL_DEST_ID"), Some(snap.disks[1].id.unique.as_str()));
    assert_eq!(
        get("SL_DEST_SIZE"),
        Some(snap.disks[1].size.to_string().as_str())
    );
    assert_eq!(get("SL_DEST_STYLE"), Some("gpt"));
    assert_eq!(get("SL_OFFSET"), None);
    assert!(run_line(&prepared).contains("Disk 0"));
    assert!(run_line(&prepared).contains("Disk 1"));
    assert!(expected(&prepared, Some(&snap.disks[1])).is_ok());
    assert!(done_text(&prepared, Some(&snap.disks[1])).contains("Disk 1"));

    let event = clone_progress(&serde_json::json!({
        "kind": "clone_progress",
        "done": 64 * 1024 * 1024_u64,
        "total": 128 * 1024 * 1024_u64
    }))
    .unwrap();
    assert_eq!(
        event,
        crate::OpEvent::Progress {
            pct: Some(50.0),
            text: "Copied 64 MB of 128 MB".into(),
        }
    );
    assert!(
        failure_text_for(&prepared.request.op, &DiskError::Cancelled).contains("partial clone")
    );
}

#[test]
fn the_verify_read_must_show_the_expected_effect() {
    let snap = snap();
    let request = request_on(&snap, &e_id(), OpKind::Delete, "E:");
    let prepared = decide(&request, &snap, NOW_MS, None).unwrap();
    assert!(expected(&prepared, Some(&prepared.disk)).is_err());
    assert!(expected(&prepared, None).is_err());
    let mut after = prepared.disk.clone();
    after
        .partitions
        .retain(|p| p.extent != request.target.extent);
    assert!(expected(&prepared, Some(&after)).is_ok());
    assert!(done_text(&prepared, Some(&after)).starts_with("Deleted E:"));

    let label = request_on(
        &snap,
        &e_id(),
        OpKind::SetLabel {
            label: "Media".into(),
        },
        "",
    );
    let prepared = decide(&label, &snap, NOW_MS, None).unwrap();
    assert!(expected(&prepared, Some(&prepared.disk)).is_err());
    let mut after = prepared.disk.clone();
    let at = index_of(&after, &e_id());
    if let Some(volume) = after.partitions[at].volume.as_mut() {
        volume.label = "Media".into();
    }
    assert!(expected(&prepared, Some(&after)).is_ok());
}

#[test]
fn failures_say_the_layout_was_read_again() {
    assert!(failure_text(&DiskError::Cancelled).starts_with("Cancelled."));
    let text = failure_text(&DiskError::Helper {
        code: 1,
        text: "Access denied".into(),
    });
    assert_eq!(
        text,
        "Access denied The layout may have changed; it was read again."
    );
}

#[test]
fn analyze_output_folds_into_an_analysis() {
    let snap = snap();
    let disk = &snap.disks[1];
    let mut analysis = analyze::empty(&disk.id, "f");
    let lines = [
        r#"{"kind":"counters","temperature_max":51,"power_on_hours":"8123","wear":3,"read_uncorrected":0}"#,
        r#"{"kind":"supported","offset":1048576,"size":2097152,"min":1048576,"max":4194304}"#,
        r#"{"kind":"bitlocker","letter":"e","protection":1,"lock":0}"#,
        r#"{"kind":"unknown"}"#,
    ];
    for line in lines {
        analyze::apply(&serde_json::from_str(line).unwrap(), disk, &mut analysis);
    }
    let counters = analysis.counters.as_ref().unwrap();
    assert_eq!(
        (counters.temperature_max_c, counters.power_on_hours),
        (Some(51), Some(8123))
    );
    assert_eq!(
        analysis.supported,
        vec![(Extent::new(1 << 20, 2 << 20), 1 << 20, 4 << 20)]
    );
    assert_eq!(analysis.bitlocker.len(), 1);
    assert_eq!(analysis.bitlocker[0].0, e_id());
    assert_eq!(
        analyze::bitlocker_of(Some(0), Some(1)),
        crate::BitLocker::Locked
    );
}
