//! Read-side of the contract (W.6): markers, briefs and the lifecycle calls
//! the Watch screen makes.

use std::net::SocketAddr;
use std::time::SystemTime;

use sweeploom_core::ProcessKey;

use super::places::norm_name;
use super::types::{Alert, AlertId, AlertState, Family, Mute, Severity};
use super::{AlertBrief, Mark, Query, Watch};
use crate::prefs::Prefs;

/// Briefs per query.
const BRIEFS_MAX: usize = 8;

fn open(alert: &Alert) -> bool {
    matches!(alert.state, AlertState::New | AlertState::Seen)
}

impl Watch {
    fn mark(&self, hit: impl Fn(&Alert) -> bool) -> Option<Mark> {
        let mut mark: Option<Mark> = None;
        for alert in self
            .book
            .alerts
            .iter()
            .filter(|alert| open(alert) && hit(alert))
        {
            let slot = mark.get_or_insert(Mark {
                severity: Severity::Low,
                count: 0,
            });
            slot.severity = slot.severity.max(alert.severity);
            slot.count += 1;
        }
        mark
    }

    /// Marker for an app, by image name.
    pub(crate) fn mark_app(&self, name: &str) -> Option<Mark> {
        let name = norm_name(name);
        self.mark(|alert| norm_name(&alert.actor.name) == name)
    }

    /// Marker for a process.
    pub(crate) fn mark_process(&self, key: ProcessKey) -> Option<Mark> {
        self.mark(|alert| alert.procs.contains(&key))
    }

    /// Marker for a destination group.
    pub(crate) fn mark_dest(&self, group: &str) -> Option<Mark> {
        self.mark(|alert| alert.dest.as_deref() == Some(group))
    }

    /// Marker for a service label.
    pub(crate) fn mark_service(&self, label: &str) -> Option<Mark> {
        self.mark(|alert| alert.service.as_deref() == Some(label))
    }

    /// Marker for one connection: the network alerts of its owner.
    pub(crate) fn mark_flow(&self, owner: ProcessKey, _remote: Option<SocketAddr>) -> Option<Mark> {
        self.mark(|alert| alert.rule.family == Family::Network && alert.procs.contains(&owner))
    }
    /// New and Seen alerts about `query`, most severe and newest first, at most 8.
    pub(crate) fn alerts_for(&self, query: Query<'_>) -> Vec<AlertBrief> {
        let hit = |alert: &Alert| match query {
            Query::App(name) => norm_name(&alert.actor.name) == norm_name(name),
            Query::Process(keys) => alert.procs.iter().any(|key| keys.contains(key)),
            Query::Dest(group) => alert.dest.as_deref() == Some(group),
            Query::Service(label) => alert.service.as_deref() == Some(label),
        };
        let mut found: Vec<&Alert> = self
            .book
            .alerts
            .iter()
            .filter(|alert| open(alert) && hit(alert))
            .collect();
        found.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then(b.last_seen.cmp(&a.last_seen))
        });
        found
            .into_iter()
            .take(BRIEFS_MAX)
            .map(|alert| AlertBrief {
                id: alert.id,
                severity: alert.severity,
                title: alert.title.clone(),
                last_seen: alert.last_seen,
            })
            .collect()
    }

    /// True when Watch wants light samples on screens that do not sample.
    pub(crate) fn wants_live(&self, prefs: &Prefs) -> bool {
        prefs.watch_live && !self.inert
    }

    /// Every alert, for the Watch screen.
    pub(crate) fn alerts(&self) -> &[Alert] {
        &self.book.alerts
    }

    /// One alert.
    pub(crate) fn alert(&self, id: AlertId) -> Option<&Alert> {
        self.book.get(id)
    }

    /// New alerts and their highest severity, for the badge.
    pub(crate) fn new_mark(&self) -> Option<Mark> {
        self.mark(|alert| alert.state == AlertState::New)
    }

    /// New Medium and High alerts, for the tray tooltip.
    pub(crate) fn new_count(&self) -> usize {
        self.book.new_count()
    }

    /// The new-alert count for the tray, when it changed since it was last shown.
    pub(crate) fn tray_changed(&mut self) -> Option<usize> {
        let n = self.new_count();
        (self.tray_shown != Some(n)).then(|| {
            self.tray_shown = Some(n);
            n
        })
    }

    /// The tray text was replaced; show the count again.
    pub(crate) fn forget_tray(&mut self) {
        self.tray_shown = None;
    }

    /// Alerts that are new or reopened since the last call.
    pub(crate) fn take_fresh(&mut self) -> Vec<AlertId> {
        std::mem::take(&mut self.fresh)
    }

    /// Open an alert in the detail; it becomes Seen.
    pub(crate) fn select(&mut self, id: AlertId) {
        self.selected = Some(id);
        self.book.mark_seen(id);
    }

    /// Every New alert becomes Seen.
    pub(crate) fn mark_all_seen(&mut self) {
        self.book.mark_all_seen();
    }

    /// Hide an alert (Undo is available until the next dismissal).
    pub(crate) fn dismiss(&mut self, id: AlertId) {
        self.book.dismiss(id, SystemTime::now());
    }

    /// Undo the last dismissal.
    pub(crate) fn undo_dismiss(&mut self) {
        self.book.undo_dismiss();
    }

    /// Bring a dismissed alert back.
    pub(crate) fn restore(&mut self, id: AlertId) {
        self.book.restore(id);
    }

    /// Mute the alert's app, for its rule only or for all rules.
    pub(crate) fn mute(&mut self, id: AlertId, all_rules: bool) {
        let Some(alert) = self.book.get(id) else {
            return;
        };
        let key = self.book.actor_key(id).to_owned();
        let label = alert.actor.name.clone();
        let mute = if all_rules {
            Mute::App(key)
        } else {
            Mute::RuleApp(alert.rule, key)
        };
        self.book.mute(mute, label, SystemTime::now());
    }

    /// Mutes with their app names.
    pub(crate) fn mutes(&self) -> &[(Mute, String)] {
        &self.book.mutes
    }

    /// Remove mute number `at`.
    pub(crate) fn unmute(&mut self, at: usize) {
        self.book.unmute(at);
    }

    /// The rule is on.
    pub(crate) fn rule_on(&self, id: &str) -> bool {
        !self.book.disabled.contains(id)
    }

    /// Turn a rule on or off.
    pub(crate) fn set_rule(&mut self, rule: &'static super::Rule, on: bool) {
        self.book.set_enabled(rule, on);
    }

    /// Clear alert history, first-seen times and baselines; keep mutes and the Off list.
    pub(crate) fn clear_history(&mut self) {
        self.book.clear();
        self.clear_memory();
        self.selected = None;
    }

    /// A one-line note for Rules: a corrupt store or dropped rule ids.
    pub(crate) fn note(&self) -> Option<String> {
        match (self.note, self.dropped) {
            (Some(note), _) => Some(note.to_owned()),
            (None, 0) => None,
            (None, n) => Some(format!(
                "{n} stored entries referred to rules that no longer exist and were dropped"
            )),
        }
    }

    /// `(listed, not covered)` processes in the last file batch, and whether checks stopped.
    pub(crate) fn coverage(&self) -> ((usize, usize), bool) {
        (
            self.files_coverage(),
            sweeploom_procio::background_stopped(),
        )
    }
}
