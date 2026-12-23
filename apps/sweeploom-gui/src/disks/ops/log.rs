//! The append-only operation log: `app_data/disk-ops.jsonl`, one JSON object per line,
//! rotated to `disk-ops.1.jsonl` at 1 MiB. The unelevated GUI writes it; the elevated
//! helper writes no files. An id whose last entry is the Run (or Verify) phase means the
//! GUI closed mid-operation, which the Drives toolbar reports once.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sweeploom_disks::{Disk, OpEvent, OpKind, OpRequest, Phase};

/// File name of the log.
pub(super) const FILE: &str = "disk-ops.jsonl";
/// File name of the rotated log.
pub(super) const ROTATED: &str = "disk-ops.1.jsonl";
/// Size at which the log rotates.
pub(super) const MAX_BYTES: u64 = 1 << 20;
/// What the toolbar says about an operation that ended without a result.
pub(super) const UNFINISHED: &str =
    "The last disk operation ended without a result. The layout was read again.";

/// The log file in `app_data`.
pub(super) fn path(app_data: &Path) -> PathBuf {
    app_data.join(FILE)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Append one entry. Failures are ignored: the log never stops an operation.
pub(super) fn append(app_data: &Path, id: &str, event: &str, mut fields: Value) {
    let _ = write_entry(app_data, id, event, &mut fields);
}

fn write_entry(app_data: &Path, id: &str, event: &str, fields: &mut Value) -> std::io::Result<()> {
    std::fs::create_dir_all(app_data)?;
    let file = path(app_data);
    if std::fs::metadata(&file).is_ok_and(|m| m.len() >= MAX_BYTES) {
        std::fs::rename(&file, app_data.join(ROTATED))?;
    }
    if let Value::Object(map) = fields {
        map.insert("ts".into(), json!(now_ms()));
        map.insert("id".into(), json!(id));
        map.insert("event".into(), json!(event));
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)?;
    writeln!(out, "{fields}")
}

/// The `requested` entry: the operation, its target with model, letter, label, offset and
/// size, and the fingerprint.
pub(super) fn requested(app_data: &Path, request: &OpRequest, disk: Option<&Disk>) {
    let part = disk.and_then(|d| {
        d.partitions
            .iter()
            .find(|p| p.extent == request.target.extent)
    });
    let volume = part.and_then(|p| p.volume.as_ref());
    let fields = json!({
        "op": op_word(&request.op),
        "detail": request.op,
        "disk": request.target.disk.number,
        "unique": request.target.disk.unique,
        "model": disk.map(|d| d.model.clone()),
        "letter": volume.and_then(|v| v.letters.first()).map(char::to_string),
        "label": volume.map(|v| v.label.clone()),
        "offset": request.target.extent.offset,
        "size": request.target.extent.size,
        "fingerprint": request.fingerprint,
    });
    append(app_data, &request.id, "requested", fields);
}

/// The operation as one lowercase word, for the log.
fn op_word(op: &OpKind) -> &'static str {
    match op {
        OpKind::Check => "check",
        OpKind::Repair { .. } => "repair",
        OpKind::Optimize { .. } => "optimize",
        OpKind::Format { .. } => "format",
        OpKind::Delete => "delete",
        OpKind::NewVolume { .. } => "new_volume",
        OpKind::Resize { .. } => "resize",
        OpKind::SetLetter { .. } => "letter",
        OpKind::SetLabel { .. } => "label",
        OpKind::Analyze => "analyze",
        OpKind::Clone { .. } => "clone",
    }
}

fn phase_word(phase: Phase) -> &'static str {
    match phase {
        Phase::Permission => "permission",
        Phase::Recheck => "recheck",
        Phase::Lock => "lock",
        Phase::Run => "run",
        Phase::Verify => "verify",
    }
}

/// One event as a log entry. Progress and plain log lines are not written.
pub(super) fn event(app_data: &Path, id: &str, event: &OpEvent) {
    let (name, fields) = match event {
        OpEvent::Declined => ("declined", json!({})),
        OpEvent::Phase(phase) => ("phase", json!({ "phase": phase_word(*phase) })),
        OpEvent::Blocked(block) => (
            "blocked",
            json!({ "rule": format!("{:?}", block.rule), "text": block.text }),
        ),
        OpEvent::Done {
            ok,
            text,
            fingerprint_after,
            ..
        } => (
            "done",
            json!({ "ok": ok, "text": text, "fingerprint_after": fingerprint_after }),
        ),
        OpEvent::Lost(text) => ("lost", json!({ "text": text })),
        OpEvent::Hello { .. } | OpEvent::Progress { .. } | OpEvent::Log(_) => return,
    };
    append(app_data, id, name, fields);
}

/// Mark `id` as reported, so the notice does not come back.
pub(super) fn seen(app_data: &Path, id: &str) {
    append(app_data, id, "seen", json!({}));
}

/// The id of an operation whose last entry is the Run or Verify phase, if any.
pub(super) fn unfinished(app_data: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path(app_data)).ok()?;
    unfinished_in(&text)
}

/// [`unfinished`] over the log's text.
pub(super) fn unfinished_in(text: &str) -> Option<String> {
    let mut last: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
        let event = value
            .get("event")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let phase = value
            .get("phase")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let state = if event == "phase" {
            format!("phase {phase}")
        } else {
            event.to_owned()
        };
        last.retain(|(other, _)| other != id);
        last.push((id.to_owned(), state));
    }
    last.into_iter()
        .rev()
        .find(|(_, state)| state == "phase run" || state == "phase verify")
        .map(|(id, _)| id)
}
