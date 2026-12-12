use crossbeam_channel::unbounded;

use super::*;
use crate::fake_data::{d_id, disk1};
use crate::model_ops::{Block, OpKind, Rule, Target};
use crate::model_plan::Phase;

fn request(id: &str) -> OpRequest {
    let disk = disk1();
    OpRequest {
        v: 0,
        id: id.to_owned(),
        pipe: String::new(),
        op: OpKind::Delete,
        target: Target {
            disk: disk.id.clone(),
            extent: disk.partitions[1].extent,
            volume: Some(d_id()),
        },
        fingerprint: "0123456789abcdef".into(),
        token: "D:".into(),
        issued_ms: 0,
        client_sid: String::new(),
        client_pid: 0,
    }
}

#[test]
fn the_runner_fills_id_pipe_sid_pid_and_time() {
    let id = "0123456789abcdef0123456789abcdef";
    let filled = fill(request(id), "S-1-5-21-1".into(), 42, 1_000);
    assert_eq!(filled.id, id);
    assert_eq!(filled.pipe, format!("sweeploom-diskop-{id}"));
    assert_eq!(
        (filled.client_sid.as_str(), filled.client_pid),
        ("S-1-5-21-1", 42)
    );
    assert_eq!((filled.v, filled.issued_ms), (protocol::VERSION, 1_000));

    let mut timed = request("not an id");
    timed.issued_ms = 7;
    let filled = fill(timed, "S-1-5-21-1".into(), 42, 1_000);
    assert_eq!(filled.id.len(), 32);
    assert_ne!(filled.id, "not an id");
    assert_eq!(filled.issued_ms, 7);
    assert!(filled.pipe.ends_with(&filled.id));
}

fn source(chunks: Vec<Vec<u8>>) -> impl FnMut(&mut [u8]) -> Result<usize, DiskError> {
    let mut chunks = chunks.into_iter();
    move |buffer: &mut [u8]| {
        let Some(chunk) = chunks.next() else {
            return Ok(0);
        };
        buffer[..chunk.len()].copy_from_slice(&chunk);
        Ok(chunk.len())
    }
}

fn lines(events: &[OpEvent]) -> Vec<u8> {
    events
        .iter()
        .map(|e| protocol::event_line(e) + "\n")
        .collect::<String>()
        .into_bytes()
}

#[test]
fn helper_lines_become_events_until_done() {
    let sent = [
        OpEvent::Hello { pid: 9 },
        OpEvent::Phase(Phase::Recheck),
        OpEvent::Log("Remove-Partition".into()),
        OpEvent::Done {
            ok: true,
            text: "Deleted D:.".into(),
            analysis: None,
            fingerprint_after: Some("fedcba9876543210".into()),
        },
        OpEvent::Log("after done".into()),
    ];
    let bytes = lines(&sent);
    let (head, tail) = bytes.split_at(10);
    let mut read = source(vec![head.to_vec(), tail.to_vec()]);
    let (tx, rx) = unbounded();
    assert_eq!(relay(&mut read, &tx), Ending::Finished);
    let got: Vec<OpEvent> = rx.try_iter().collect();
    assert_eq!(got, sent[..4].to_vec());
}

#[test]
fn unknown_lines_are_skipped_and_garbage_breaks() {
    let (tx, rx) = unbounded();
    let mut read = source(vec![b"{\"t\":\"future\"}\n".to_vec()]);
    assert_eq!(relay(&mut read, &tx), Ending::Closed);
    assert_eq!(rx.try_iter().count(), 0);
    let mut read = source(vec![b"not json\n".to_vec()]);
    assert!(matches!(relay(&mut read, &tx), Ending::Broken(_)));
    let blocked = OpEvent::Blocked(Block {
        rule: Rule::InUse,
        text: "Close programs using D:, then try again.".into(),
    });
    let mut read = source(vec![lines(std::slice::from_ref(&blocked))]);
    assert_eq!(relay(&mut read, &tx), Ending::Finished);
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![blocked]);
    let mut failing = |_: &mut [u8]| -> Result<usize, DiskError> { Err(DiskError::Timeout) };
    assert!(matches!(relay(&mut failing, &tx), Ending::Broken(_)));
}

#[test]
fn an_end_without_done_is_lost_with_the_exit_code_in_words() {
    assert_eq!(lost(&Ending::Finished, Some(5)), None);
    assert_eq!(
        lost(&Ending::Closed, Some(4)),
        Some(OpEvent::Lost(protocol::exit_text(4)))
    );
    assert!(matches!(
        lost(&Ending::Closed, None),
        Some(OpEvent::Lost(_))
    ));
    assert!(matches!(
        lost(&Ending::Broken("x".into()), Some(0)),
        Some(OpEvent::Lost(text)) if text.contains("could not read")
    ));
}
