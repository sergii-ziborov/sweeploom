//! AlertBook: folding findings into alerts, lifecycle, mutes and caps (W.5).

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;

use super::catalog::{self, Rule};
use super::finding::Finding;
use super::types::{Alert, AlertId, AlertState, Evidence, Mute, Severity};

/// Alerts kept.
pub(crate) const MAX_ALERTS: usize = 500;
/// Evidence lines per alert.
pub(crate) const MAX_EVIDENCE: usize = 20;
/// Alerts `fold` may add past the cap before trimming; `Watch::on_sample`
/// trims to the cap after every sample.
const EVICT_SLACK: usize = 64;
/// Live processes per alert.
const MAX_PROCS: usize = 8;
/// Purge after this long without a new observation.
const RETAIN: Duration = Duration::from_secs(14 * 24 * 3600);
/// Dismissed alerts go sooner.
const RETAIN_DISMISSED: Duration = Duration::from_secs(7 * 24 * 3600);
/// New evidence this long after a dismissal reopens the alert.
const REFIRE_AFTER: Duration = Duration::from_secs(24 * 3600);

/// Every alert, mute and turned-off rule.
#[derive(Default)]
pub(crate) struct Book {
    /// Alerts, in creation order.
    pub alerts: Vec<Alert>,
    /// Actor key of each alert.
    pub keys: HashMap<AlertId, String>,
    /// Mutes.
    pub mutes: Vec<(Mute, String)>,
    /// Rules turned off.
    pub disabled: HashSet<&'static str>,
    /// Something changed since the last save.
    pub dirty: bool,
    /// The last dismissal, for Undo.
    pub undo: Option<(AlertId, AlertState)>,
    /// Position of each alert in `alerts`; checked on use, rebuilt when stale.
    index: HashMap<AlertId, usize>,
}

fn older(now: SystemTime, then: SystemTime, limit: Duration) -> bool {
    now.duration_since(then).is_ok_and(|age| age > limit)
}

impl Book {
    /// The alert with this id.
    pub(crate) fn get(&self, id: AlertId) -> Option<&Alert> {
        self.alerts.iter().find(|alert| alert.id == id)
    }

    fn get_mut(&mut self, id: AlertId) -> Option<&mut Alert> {
        self.alerts.iter_mut().find(|alert| alert.id == id)
    }

    /// The actor key of an alert.
    pub(crate) fn actor_key(&self, id: AlertId) -> &str {
        self.keys.get(&id).map_or("", String::as_str)
    }

    /// Dropped by a mute.
    pub(crate) fn muted(&self, rule: &Rule, actor_key: &str) -> bool {
        self.mutes.iter().any(|(mute, _)| match mute {
            Mute::App(key) => key == actor_key,
            Mute::RuleApp(muted, key) => *muted == rule && key == actor_key,
        })
    }

    /// An open (not dismissed) alert of this actor whose rule matches.
    pub(crate) fn has_open(&self, actor_key: &str, rule: &dyn Fn(&str) -> bool) -> bool {
        self.alerts.iter().any(|alert| {
            !alert.state.is_dismissed()
                && rule(alert.rule.id)
                && self.actor_key(alert.id) == actor_key
        })
    }

    /// Fold one finding. Returns the id when the alert is new or reopened.
    pub(crate) fn fold(&mut self, finding: Finding, now: SystemTime) -> Option<AlertId> {
        let rule = catalog::by_id(finding.rule)?;
        if self.disabled.contains(rule.id) || self.muted(rule, &finding.actor_key) {
            return None;
        }
        let id = AlertId::new(rule.id, &finding.actor_key, &finding.target);
        let evidence = Evidence {
            at: now,
            key: finding.key.clone(),
            text: super::redact::text(&finding.text),
        };
        self.dirty = true;
        if let Some(at) = self.position(id) {
            return update(&mut self.alerts[at], finding, evidence, now).then_some(id);
        }
        self.keys.insert(id, finding.actor_key.clone());
        self.index.insert(id, self.alerts.len());
        self.alerts.push(Alert {
            id,
            rule,
            severity: finding.severity,
            actor: finding.actor,
            target: finding.target,
            title: super::redact::text(&finding.title),
            first_seen: now,
            last_seen: now,
            count: 1,
            evidence: VecDeque::from([evidence]),
            last_card: finding.card.clone(),
            card: finding.card,
            blind: finding.blind,
            procs: finding.proc.into_iter().collect(),
            dest: finding.dest,
            service: finding.service,
            path: finding.path,
            state: AlertState::New,
            refired: false,
        });
        if self.alerts.len() > MAX_ALERTS + EVICT_SLACK {
            self.trim();
        }
        Some(id)
    }

    /// Where the alert with this id sits. A hash lookup; a scan only after
    /// alerts were removed or added from outside `fold`.
    fn position(&mut self, id: AlertId) -> Option<usize> {
        if let Some(&at) = self.index.get(&id)
            && self.alerts.get(at).is_some_and(|alert| alert.id == id)
        {
            return Some(at);
        }
        // `keys` holds exactly the ids in `alerts`.
        if !self.keys.contains_key(&id) {
            return None;
        }
        let at = self.alerts.iter().position(|alert| alert.id == id)?;
        fold::reindex(&self.alerts, &mut self.index);
        Some(at)
    }

    /// Keep at most [`MAX_ALERTS`]: dismissed go first, then Low, then any;
    /// the oldest `last_seen` first within each.
    pub(crate) fn trim(&mut self) {
        if fold::trim(&mut self.alerts, MAX_ALERTS) {
            let ids: HashSet<AlertId> = self.alerts.iter().map(|alert| alert.id).collect();
            self.keys.retain(|id, _| ids.contains(id));
            fold::reindex(&self.alerts, &mut self.index);
        }
    }

    /// Drop expired alerts and processes that ended.
    pub(crate) fn tidy(&mut self, now: SystemTime, live: &dyn Fn(&ProcessKey) -> bool) {
        let before = self.alerts.len();
        self.alerts.retain(|alert| {
            let limit = if alert.state.is_dismissed() {
                RETAIN_DISMISSED
            } else {
                RETAIN
            };
            !older(now, alert.last_seen, limit)
        });
        if self.alerts.len() != before {
            self.dirty = true;
            let ids: HashSet<AlertId> = self.alerts.iter().map(|alert| alert.id).collect();
            self.keys.retain(|id, _| ids.contains(id));
        }
        for alert in &mut self.alerts {
            alert.procs.retain(|key| live(key));
        }
    }

    /// Opening the detail marks the alert seen.
    pub(crate) fn mark_seen(&mut self, id: AlertId) {
        if let Some(alert) = self
            .get_mut(id)
            .filter(|alert| alert.state == AlertState::New)
        {
            alert.state = AlertState::Seen;
            self.dirty = true;
        }
    }

    /// Every New alert becomes Seen.
    pub(crate) fn mark_all_seen(&mut self) {
        for alert in self
            .alerts
            .iter_mut()
            .filter(|alert| alert.state == AlertState::New)
        {
            alert.state = AlertState::Seen;
            self.dirty = true;
        }
    }

    /// Hide an alert; Undo restores the previous state.
    pub(crate) fn dismiss(&mut self, id: AlertId, now: SystemTime) {
        if let Some(alert) = self.get_mut(id) {
            let before = alert.state;
            alert.state = AlertState::Dismissed {
                severity: alert.severity,
                at: now,
            };
            alert.refired = false;
            self.undo = Some((id, before));
            self.dirty = true;
        }
    }

    /// Undo the last dismissal.
    pub(crate) fn undo_dismiss(&mut self) {
        if let Some((id, state)) = self.undo.take()
            && let Some(alert) = self.get_mut(id)
        {
            alert.state = state;
            self.dirty = true;
        }
    }

    /// Bring a dismissed alert back.
    pub(crate) fn restore(&mut self, id: AlertId) {
        if let Some(alert) = self.get_mut(id).filter(|alert| alert.state.is_dismissed()) {
            alert.state = AlertState::Seen;
            self.dirty = true;
        }
    }

    /// Add a mute and dismiss the alerts it covers. `label` is the app name shown in Rules.
    pub(crate) fn mute(&mut self, mute: Mute, label: String, now: SystemTime) {
        if self.mutes.iter().any(|(known, _)| *known == mute) {
            return;
        }
        self.mutes.push((mute, label));
        let ids: Vec<AlertId> = self
            .alerts
            .iter()
            .filter(|alert| !alert.state.is_dismissed())
            .filter(|alert| self.muted(alert.rule, self.actor_key(alert.id)))
            .map(|alert| alert.id)
            .collect();
        for id in ids {
            self.dismiss(id, now);
        }
        self.undo = None;
        self.dirty = true;
    }

    /// Remove mute number `at`.
    pub(crate) fn unmute(&mut self, at: usize) {
        if at < self.mutes.len() {
            self.mutes.remove(at);
            self.dirty = true;
        }
    }

    /// Turn a rule on or off.
    pub(crate) fn set_enabled(&mut self, rule: &'static Rule, on: bool) {
        let changed = if on {
            self.disabled.remove(rule.id)
        } else {
            self.disabled.insert(rule.id)
        };
        self.dirty |= changed;
    }

    /// Clear alert history; mutes and the Off list stay.
    pub(crate) fn clear(&mut self) {
        self.alerts.clear();
        self.keys.clear();
        self.undo = None;
        self.dirty = true;
    }

    /// New alerts at Medium or above, for the tray.
    pub(crate) fn new_count(&self) -> usize {
        self.alerts
            .iter()
            .filter(|alert| alert.state == AlertState::New && alert.severity >= Severity::Medium)
            .count()
    }
}

#[path = "book_fold.rs"]
mod fold;

use fold::update;

#[cfg(test)]
#[path = "book_tests.rs"]
mod tests;
