//! The process card in `watch.json`: DTO and conversion. Command lines are
//! redacted on the way out; a decoded `-EncodedCommand` was redacted when made.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sweeploom_core::ProcessSafetyClass;

use super::super::allow::label_of;
use super::super::memory::{from_ms, ms};
use super::super::types::ProcessCard;

/// A process card.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StoredCard {
    name: String,
    pid: u32,
    exe: Option<PathBuf>,
    command: String,
    parent: Option<(String, Option<PathBuf>, String)>,
    grandparent: Option<String>,
    started_ms: Option<u64>,
    class: String,
    identity: String,
    #[serde(default)]
    decoded: Option<String>,
}

const CLASSES: &[(ProcessSafetyClass, &str)] = &[
    (ProcessSafetyClass::SystemCritical, "system-critical"),
    (ProcessSafetyClass::SystemService, "system-service"),
    (ProcessSafetyClass::UserApp, "user-app"),
    (ProcessSafetyClass::DeveloperTool, "developer-tool"),
    (ProcessSafetyClass::DevServer, "dev-server"),
    (ProcessSafetyClass::Agent, "agent"),
    (ProcessSafetyClass::Helper, "helper"),
    (ProcessSafetyClass::OrphanCandidate, "orphan-candidate"),
    (ProcessSafetyClass::Unknown, "unknown"),
];

pub(super) fn card_out(card: &ProcessCard) -> StoredCard {
    StoredCard {
        name: card.name.clone(),
        pid: card.pid,
        exe: card.exe.clone(),
        command: super::super::redact::command(&card.command),
        parent: card.parent.as_ref().map(|(name, exe, command)| {
            (
                name.clone(),
                exe.clone(),
                super::super::redact::command(command),
            )
        }),
        grandparent: card.grandparent.clone(),
        started_ms: card.started.map(ms),
        class: CLASSES
            .iter()
            .find(|(class, _)| *class == card.class)
            .map_or("unknown", |(_, n)| n)
            .to_owned(),
        identity: card.identity.to_owned(),
        decoded: card.decoded.clone(),
    }
}

pub(super) fn card_in(card: StoredCard) -> ProcessCard {
    ProcessCard {
        name: card.name,
        pid: card.pid,
        exe: card.exe,
        command: card.command,
        parent: card.parent,
        grandparent: card.grandparent,
        started: card.started_ms.map(from_ms),
        class: CLASSES
            .iter()
            .find(|(_, n)| *n == card.class)
            .map_or(ProcessSafetyClass::Unknown, |(c, _)| *c),
        identity: label_of(&card.identity),
        decoded: card.decoded,
    }
}
