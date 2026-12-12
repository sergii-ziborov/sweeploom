//! Folding a finding into an alert that already exists (W.5 dedupe and refire).

use std::collections::HashMap;
use std::time::SystemTime;

use super::super::catalog::Rule;
use super::super::finding::Finding;
use super::super::types::{Actor, Alert, AlertId, AlertState, Evidence, Mute, Severity};
use super::{Book, MAX_EVIDENCE, MAX_PROCS, REFIRE_AFTER, older};

/// Fold into an existing alert. True when it reopens after a dismissal.
pub(super) fn update(
    alert: &mut Alert,
    finding: Finding,
    evidence: Evidence,
    now: SystemTime,
) -> bool {
    alert.last_seen = now;
    alert.title = super::super::redact::text(&finding.title);
    if let Some(key) = finding.proc.filter(|key| !alert.procs.contains(key)) {
        alert.procs.push(key);
        if alert.procs.len() > MAX_PROCS {
            alert.procs.remove(0);
        }
    }
    if finding.card.is_some() {
        alert.last_card = finding.card;
    }
    let rose = finding.severity > alert.severity;
    // A trusted session's own activity or a signed app's poll takes the new,
    // lower severity; anything else only ever raises it.
    let calm = finding.severity == Severity::Info || finding.poll;
    alert.severity = if calm {
        finding.severity
    } else {
        alert.severity.max(finding.severity)
    };
    alert.poll = finding.poll;
    if finding.origin.is_some() {
        alert.origin = finding.origin;
    }
    alert.dest = alert.dest.take().or(finding.dest);
    alert.service = alert.service.take().or(finding.service);
    alert.path = alert.path.take().or(finding.path);
    for line in finding.blind {
        if !alert.blind.contains(&line) {
            alert.blind.push(line);
        }
    }
    if same_actor(&alert.actor, &finding.actor) && alert.actor.exe.is_none() {
        alert.actor.exe = finding.actor.exe;
    }
    let fresh = !alert.evidence.iter().any(|known| known.key == evidence.key);
    if fresh {
        alert.count = alert.count.saturating_add(1);
        alert.evidence.push_front(evidence);
        alert.evidence.truncate(MAX_EVIDENCE);
    }
    let AlertState::Dismissed { severity, at } = alert.state else {
        return false;
    };
    let late = fresh && older(now, at, REFIRE_AFTER);
    let reopen = (rose && alert.severity > severity) || late;
    if reopen {
        alert.state = AlertState::New;
        alert.refired = true;
    }
    reopen
}

fn same_actor(a: &Actor, b: &Actor) -> bool {
    a.name.eq_ignore_ascii_case(&b.name)
}

/// Rebuild the id → position map.
pub(super) fn reindex(alerts: &[Alert], index: &mut HashMap<AlertId, usize>) {
    index.clear();
    index.extend(alerts.iter().enumerate().map(|(at, alert)| (alert.id, at)));
}

/// Drop alerts down to `cap` in one pass. True when any went.
pub(super) fn trim(alerts: &mut Vec<Alert>, cap: usize) -> bool {
    if alerts.len() <= cap {
        return false;
    }
    let class = |alert: &Alert| {
        if alert.state.is_dismissed() {
            0
        } else if alert.severity <= Severity::Low {
            1
        } else {
            2
        }
    };
    let mut order: Vec<usize> = (0..alerts.len()).collect();
    order.sort_by_key(|&at| (class(&alerts[at]), alerts[at].last_seen));
    let mut gone = vec![false; alerts.len()];
    for &at in &order[..alerts.len() - cap] {
        gone[at] = true;
    }
    let mut at = 0;
    alerts.retain(|_| {
        at += 1;
        !gone[at - 1]
    });
    true
}

/// Rules where "mute this rule for the app" covers one target (one pattern),
/// not every pattern of the app: muting `policy bypass` must not hide `decode and run`.
pub(crate) const TARGETED: &[&str] = &["app.cmdline"];

impl Book {
    /// Dropped by a mute.
    ///
    /// A rule mute is `actor_key`, or `actor_key|target` when it covers one
    /// target only (see [`TARGETED`]).
    pub(crate) fn muted(&self, rule: &Rule, actor_key: &str, target: &str) -> bool {
        let one_target = |key: &str| {
            key.strip_prefix(actor_key)
                .and_then(|rest| rest.strip_prefix('|'))
                == Some(target)
        };
        self.mutes.iter().any(|(mute, _)| match mute {
            Mute::App(key) => key == actor_key,
            Mute::RuleApp(muted, key) => *muted == rule && (key == actor_key || one_target(key)),
        })
    }
}
