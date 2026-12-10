//! `watch.json`: serde DTOs and conversion (W.5). Rule ids are strings on
//! disk and map back through the catalog; unknown ids are dropped and counted.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sweeploom_core::ProcessSafetyClass;

use super::allow::label_of;
use super::book::Book;
use super::catalog::by_id;
use super::finding::BLIND;
use super::memory::{from_ms, ms};
use super::persist::Baselines;
use super::types::{Actor, Alert, AlertId, AlertState, Evidence, Mute, ProcessCard, Severity};

#[path = "store_io.rs"]
mod io;

pub(crate) use io::{LOCKED_NOTE, Store, load};

/// File format version.
pub(crate) const VERSION: u32 = 1;

/// The whole file.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredFile {
    /// Format version.
    pub version: u32,
    /// Rules turned off.
    pub disabled: Vec<String>,
    /// Mutes.
    pub mutes: Vec<StoredMute>,
    /// Alerts.
    pub alerts: Vec<StoredAlert>,
    /// Canonical exe → first seen, unix ms.
    pub exe_seen: BTreeMap<String, u64>,
    /// Product folder → first seen, unix ms.
    pub products: BTreeMap<String, u64>,
    /// Persistence baselines.
    pub baselines: Baselines,
}

/// One mute; `rule` is None for "all rules".
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StoredMute {
    /// Rule id.
    pub rule: Option<String>,
    /// Actor key.
    pub app: String,
    /// App name shown in Rules.
    #[serde(default)]
    pub label: String,
}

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
}

/// One alert.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StoredAlert {
    rule: String,
    severity: Severity,
    actor: String,
    exe: Option<PathBuf>,
    actor_key: String,
    target: String,
    title: String,
    first_ms: u64,
    last_ms: u64,
    count: u32,
    evidence: Vec<(u64, String, String)>,
    card: Option<StoredCard>,
    last_card: Option<StoredCard>,
    blind: Vec<String>,
    dest: Option<String>,
    service: Option<String>,
    path: Option<PathBuf>,
    /// "new", "seen" or "dismissed".
    state: String,
    dismissed: Option<(Severity, u64)>,
    refired: bool,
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

fn card_out(card: &ProcessCard) -> StoredCard {
    StoredCard {
        name: card.name.clone(),
        pid: card.pid,
        exe: card.exe.clone(),
        command: super::redact::command(&card.command),
        parent: card.parent.as_ref().map(|(name, exe, command)| {
            (name.clone(), exe.clone(), super::redact::command(command))
        }),
        grandparent: card.grandparent.clone(),
        started_ms: card.started.map(ms),
        class: CLASSES
            .iter()
            .find(|(class, _)| *class == card.class)
            .map_or("unknown", |(_, n)| n)
            .to_owned(),
        identity: card.identity.to_owned(),
    }
}

fn card_in(card: StoredCard) -> ProcessCard {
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
    }
}

fn alert_out(alert: &Alert, actor_key: &str) -> StoredAlert {
    let (state, dismissed) = match alert.state {
        AlertState::New => ("new", None),
        AlertState::Seen => ("seen", None),
        AlertState::Dismissed { severity, at } => ("dismissed", Some((severity, ms(at)))),
    };
    StoredAlert {
        rule: alert.rule.id.to_owned(),
        severity: alert.severity,
        actor: alert.actor.name.clone(),
        exe: alert.actor.exe.clone(),
        actor_key: actor_key.to_owned(),
        target: alert.target.clone(),
        title: super::redact::text(&alert.title),
        first_ms: ms(alert.first_seen),
        last_ms: ms(alert.last_seen),
        count: alert.count,
        evidence: alert
            .evidence
            .iter()
            .map(|e| (ms(e.at), e.key.clone(), super::redact::text(&e.text)))
            .collect(),
        card: alert.card.as_ref().map(card_out),
        last_card: alert.last_card.as_ref().map(card_out),
        blind: alert.blind.iter().map(|line| (*line).to_owned()).collect(),
        dest: alert.dest.clone(),
        service: alert.service.clone(),
        path: alert.path.clone(),
        state: state.to_owned(),
        dismissed,
        refired: alert.refired,
    }
}

fn alert_in(stored: StoredAlert) -> Option<(Alert, String)> {
    let rule = by_id(&stored.rule)?;
    let state = match (stored.state.as_str(), stored.dismissed) {
        ("dismissed", Some((severity, at))) => AlertState::Dismissed {
            severity,
            at: from_ms(at),
        },
        ("new", _) => AlertState::New,
        _ => AlertState::Seen,
    };
    let alert = Alert {
        id: AlertId::new(rule.id, &stored.actor_key, &stored.target),
        rule,
        severity: stored.severity,
        actor: Actor {
            name: stored.actor,
            exe: stored.exe,
        },
        target: stored.target,
        title: stored.title,
        first_seen: from_ms(stored.first_ms),
        last_seen: from_ms(stored.last_ms),
        count: stored.count,
        evidence: stored
            .evidence
            .into_iter()
            .take(super::book::MAX_EVIDENCE)
            .map(|(at, key, text)| Evidence {
                at: from_ms(at),
                key,
                text,
            })
            .collect::<VecDeque<_>>(),
        card: stored.card.map(card_in),
        last_card: stored.last_card.map(card_in),
        blind: stored
            .blind
            .iter()
            .filter_map(|line| BLIND.iter().find(|known| *known == line).copied())
            .collect(),
        procs: Vec::new(),
        dest: stored.dest,
        service: stored.service,
        path: stored.path,
        state,
        refired: stored.refired,
    };
    Some((alert, stored.actor_key))
}

/// Book → DTOs.
pub(crate) fn book_out(book: &Book, file: &mut StoredFile) {
    let mut disabled: Vec<String> = book.disabled.iter().map(|id| (*id).to_owned()).collect();
    disabled.sort();
    file.disabled = disabled;
    file.mutes = book
        .mutes
        .iter()
        .map(|(mute, label)| match mute {
            Mute::App(app) => StoredMute {
                rule: None,
                app: app.clone(),
                label: label.clone(),
            },
            Mute::RuleApp(rule, app) => StoredMute {
                rule: Some(rule.id.to_owned()),
                app: app.clone(),
                label: label.clone(),
            },
        })
        .collect();
    file.alerts = book
        .alerts
        .iter()
        .map(|alert| alert_out(alert, book.actor_key(alert.id)))
        .collect();
}

/// DTOs → book. Returns how many entries had unknown rule ids.
pub(crate) fn book_in(file: &mut StoredFile, book: &mut Book) -> usize {
    let mut dropped = 0;
    for id in file.disabled.drain(..) {
        match by_id(&id) {
            Some(rule) => {
                book.disabled.insert(rule.id);
            }
            None => dropped += 1,
        }
    }
    for mute in file.mutes.drain(..) {
        let made = match mute.rule {
            None => Some(Mute::App(mute.app)),
            Some(id) => by_id(&id).map(|rule| Mute::RuleApp(rule, mute.app)),
        };
        match made {
            Some(made) => book.mutes.push((made, mute.label)),
            None => dropped += 1,
        }
    }
    for stored in file.alerts.drain(..) {
        match alert_in(stored) {
            Some((alert, key)) if book.get(alert.id).is_none() => {
                book.keys.insert(alert.id, key);
                book.alerts.push(alert);
            }
            Some(_) => {}
            None => dropped += 1,
        }
    }
    dropped
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
