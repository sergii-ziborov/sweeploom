//! Requests round trip and refuse every malformed field; event lines round trip.

use super::*;
use crate::fake_data::{GIB, NOW_MS, d_id, disk1};
use crate::model::Extent;
use crate::model_ops::{FsChoice, Rule, Target};
use crate::model_plan::Phase;
use crate::model_volume::VolumeId;

fn request() -> OpRequest {
    let disk = disk1();
    let id = "0123456789abcdef0123456789abcdef".to_owned();
    OpRequest {
        v: 1,
        pipe: pipe_name(&id),
        id,
        op: OpKind::Format {
            fs: FsChoice::Ntfs,
            label: "Archive".into(),
            quick: true,
            unit: Some(4096),
        },
        target: Target {
            disk: disk.id.clone(),
            extent: disk.partitions[1].extent,
            volume: Some(d_id()),
        },
        fingerprint: crate::fingerprint::of_disk(&disk),
        token: "D:".into(),
        issued_ms: NOW_MS,
        client_sid: "S-1-5-21-1004336348-1177238915-682003330-512".into(),
        client_pid: 4242,
    }
}

fn refused(edit: impl FnOnce(&mut OpRequest)) -> bool {
    let mut bad = request();
    edit(&mut bad);
    let Ok(text) = serde_json::to_vec(&bad).map(|json| URL_SAFE_NO_PAD.encode(json)) else {
        return true;
    };
    decode_request(&text).is_err()
}

#[test]
fn a_request_round_trips_as_base64url_without_padding() {
    let text = encode_request(&request()).unwrap();
    assert!(!text.contains(['=', '+', '/']));
    assert_eq!(decode_request(&text).unwrap(), request());
}

#[test]
fn clone_requests_round_trip_and_require_a_destination() {
    let mut clone = request();
    clone.op = OpKind::Clone {
        destination: Some(disk1().id),
    };
    clone.target.extent = Extent::new(0, 0);
    clone.target.volume = None;
    clone.token = "DISK 1".into();
    let encoded = encode_request(&clone).unwrap();
    assert_eq!(decode_request(&encoded).unwrap(), clone);
    assert!(refused(|r| r.op = OpKind::Clone { destination: None }));
}

#[test]
fn every_malformed_field_is_refused() {
    assert!(refused(|r| r.v = 2));
    assert!(refused(|r| r.id = "XYZ".into()));
    assert!(refused(|r| r.id = "0123456789ABCDEF0123456789ABCDEF".into()));
    assert!(refused(|r| r.pipe = "sweeploom-diskop-other".into()));
    assert!(refused(|r| r.client_sid = "S-1-5-x".into()));
    assert!(refused(|r| r.client_sid = "admin".into()));
    assert!(refused(|r| r.client_pid = 0));
    assert!(refused(|r| r.fingerprint = "short".into()));
    assert!(refused(|r| r.token = "a\nb".into()));
    assert!(refused(|r| r.target.volume = Some(VolumeId("C:\\".into()))));
    assert!(refused(
        |r| r.target.volume = Some(VolumeId("\\\\?\\Volume{x}\\".into()))
    ));
    assert!(refused(|r| {
        r.op = OpKind::SetLabel {
            label: "bad|label".into(),
        };
    }));
    assert!(refused(|r| {
        r.op = OpKind::SetLetter { letter: Some('1') };
    }));
    assert!(refused(|r| {
        r.op = OpKind::SetLetter { letter: Some('e') };
    }));
    assert!(refused(|r| {
        r.op = OpKind::NewVolume {
            extent: Extent::new(0, GIB),
            fs: FsChoice::ExFat,
            label: String::new(),
            letter: Some('\u{e9}'),
        };
    }));
    assert!(!refused(|r| r.op = OpKind::Analyze));
    assert!(decode_request("not base64 !").is_err());
    assert!(decode_request(&URL_SAFE_NO_PAD.encode(b"{}")).is_err());
}

#[test]
fn oversize_requests_are_refused_both_ways() {
    let mut big = request();
    big.op = OpKind::SetLabel {
        label: "x".repeat(20_000),
    };
    assert!(encode_request(&big).is_err());
    assert!(decode_request(&"A".repeat(MAX_REQUEST_BYTES + 1)).is_err());
}

#[test]
fn stale_and_future_requests_are_refused() {
    let r = request();
    assert!(check_time(&r, NOW_MS).is_ok());
    assert!(check_time(&r, NOW_MS + MAX_AGE_MS).is_ok());
    assert!(check_time(&r, NOW_MS + MAX_AGE_MS + 1).is_err());
    assert!(check_time(&r, NOW_MS - 4_000).is_ok());
    assert!(check_time(&r, NOW_MS - 6_000).is_err());
}

#[test]
fn event_lines_round_trip_and_use_the_wire_names() {
    let events = [
        OpEvent::Declined,
        OpEvent::Hello { pid: 7 },
        OpEvent::Phase(Phase::Recheck),
        OpEvent::Progress {
            pct: Some(42.0),
            text: "Defragmenting".into(),
        },
        OpEvent::Log("Remove-Partition".into()),
        OpEvent::Blocked(Block {
            rule: Rule::InUse,
            text: "Close programs using E:, then try again.".into(),
        }),
        OpEvent::Done {
            ok: true,
            text: "Deleted E:.".into(),
            analysis: Some(crate::fake_data::analysis(&disk1(), "f")),
            fingerprint_after: Some("0011223344556677".into()),
        },
        OpEvent::Lost("pipe broke".into()),
    ];
    for event in events {
        let line = event_line(&event);
        assert!(!line.contains('\n'));
        assert_eq!(parse_event(&line).unwrap(), event, "{line}");
    }
    assert_eq!(
        event_line(&OpEvent::Phase(Phase::Recheck)),
        r#"{"t":"phase","phase":"recheck"}"#
    );
    let blocked = event_line(&OpEvent::Blocked(Block {
        rule: Rule::InUse,
        text: "x".into(),
    }));
    assert!(blocked.contains(r#""rule":"in_use""#), "{blocked}");
}

#[test]
fn unknown_types_are_skipped_and_garbage_is_an_error() {
    assert_eq!(
        parse_event(r#"{"t":"future_thing","x":1}"#),
        Err(DiskError::Unsupported("unknown message"))
    );
    assert!(matches!(parse_event("{not json"), Err(DiskError::Parse(_))));
    assert!(matches!(
        parse_event(r#"{"t":"phase","phase":"nap"}"#),
        Err(DiskError::Parse(_))
    ));
    assert!(parse_event(&"x".repeat(MAX_LINE_BYTES + 1)).is_err());
    let hello = r#"{"t":"hello","pid":3,"extra":true}"#;
    assert_eq!(parse_event(hello).unwrap(), OpEvent::Hello { pid: 3 });
}

#[test]
fn control_lines_and_helpers() {
    let id = new_id();
    assert_eq!(id.len(), 32);
    assert_ne!(id, new_id());
    assert_eq!(parse_control(&go_line(&id)).unwrap(), Control::Go(id));
    assert_eq!(parse_control(&cancel_line()).unwrap(), Control::Cancel);
    assert!(parse_control(&event_line(&OpEvent::Declined)).is_err());
    assert!(parse_event(&cancel_line()).is_err());
    assert!(exit_text(exit::CHANGED).contains("layout changed"));
    assert!(exit_text(exit::PIPE).contains("could not talk"));
    assert!(exit_text(99).contains("99"));
    assert_eq!(op_name(&OpKind::Delete), "Delete");
    assert!(is_volume_path(&d_id().0));
}
