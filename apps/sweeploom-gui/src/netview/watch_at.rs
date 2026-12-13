//! Watch as it stood at the moment the screen shows. Live, every open alert
//! counts. While the timeline shows a past moment, an alert whose first
//! observation came later marks nothing and is not listed.

use std::net::SocketAddr;
use std::time::SystemTime;

use sweeploom_core::{NetProto, ProcessKey};

use crate::watch::{Alert, AlertBrief, AlertState, Family, Mark, Query, Severity, Watch};

/// Briefs per query.
const BRIEFS_MAX: usize = 8;

/// Read-side queries of Watch, as of `at` (`None`: now).
#[derive(Clone, Copy)]
pub(crate) struct WatchAt<'a> {
    watch: &'a Watch,
    at: Option<SystemTime>,
}

/// Image name without case and `.exe`, as the markers compare apps.
fn norm(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

fn brief(alert: &Alert) -> AlertBrief {
    AlertBrief {
        id: alert.id,
        severity: alert.severity,
        title: alert.title.clone(),
        last_seen: alert.last_seen,
    }
}

/// An alert of `owner` that is about this connection: its destination matches,
/// or it has none (a listener, a proxy) and so marks every connection of the owner.
fn flow_hit(
    alert: &Alert,
    owner: ProcessKey,
    remote: Option<SocketAddr>,
    group: Option<&str>,
) -> bool {
    if alert.rule.family != Family::Network || !alert.procs.contains(&owner) {
        return false;
    }
    match alert.dest.as_deref() {
        Some(dest) => {
            group == Some(dest) || remote.is_some_and(|remote| remote.ip().to_string() == dest)
        }
        None => true,
    }
}

impl<'a> WatchAt<'a> {
    /// Watch as of `at`.
    pub(crate) fn new(watch: &'a Watch, at: Option<SystemTime>) -> Self {
        Self { watch, at }
    }

    /// The alert existed at the shown moment.
    fn existed(&self, alert: &Alert) -> bool {
        self.at.is_none_or(|at| alert.first_seen <= at)
    }

    /// An alert that marks: open, not Info, and already fired.
    fn marks(&self, alert: &Alert) -> bool {
        matches!(alert.state, AlertState::New | AlertState::Seen)
            && alert.severity > Severity::Info
            && self.existed(alert)
    }

    fn mark(&self, hit: impl Fn(&Alert) -> bool) -> Option<Mark> {
        let mut mark: Option<Mark> = None;
        for alert in (self.watch.alerts().iter()).filter(|a| self.marks(a) && hit(a)) {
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
        let name = norm(name);
        self.mark(|alert| norm(&alert.actor.name) == name)
    }

    /// Marker for a destination group.
    pub(crate) fn mark_dest(&self, group: &str) -> Option<Mark> {
        self.mark(|alert| alert.dest.as_deref() == Some(group))
    }

    /// Marker for a service label.
    pub(crate) fn mark_service(&self, label: &str) -> Option<Mark> {
        self.mark(|alert| alert.service.as_deref() == Some(label))
    }

    /// Marker for one connection, knowing its destination group.
    pub(crate) fn mark_flow_to(
        &self,
        owner: ProcessKey,
        remote: Option<SocketAddr>,
        group: Option<&str>,
    ) -> Option<Mark> {
        self.mark(|alert| flow_hit(alert, owner, remote, group))
    }

    /// The alert a connection's marker opens: the most severe, then the newest.
    pub(crate) fn flow_alert(
        &self,
        owner: ProcessKey,
        remote: Option<SocketAddr>,
        group: Option<&str>,
    ) -> Option<AlertBrief> {
        (self.watch.alerts().iter())
            .filter(|alert| self.marks(alert) && flow_hit(alert, owner, remote, group))
            .max_by_key(|alert| (alert.severity, alert.last_seen))
            .map(brief)
    }

    /// Open alerts about `query`, most severe and newest first, at most 8.
    pub(crate) fn alerts_for(&self, query: Query<'_>) -> Vec<AlertBrief> {
        let hit = |alert: &Alert| match query {
            Query::App(name) => norm(&alert.actor.name) == norm(name),
            Query::Process(keys) => alert.procs.iter().any(|key| keys.contains(key)),
            Query::Dest(group) => alert.dest.as_deref() == Some(group),
            Query::Service(label) => alert.service.as_deref() == Some(label),
        };
        let found = (self.watch.alerts().iter()).filter(|alert| self.marks(alert) && hit(alert));
        top(found)
    }

    /// The open `net.listen_any` alert for a TCP listener, as the Ports screen
    /// links to it. An alert that fired after the shown moment is not shown.
    pub(crate) fn listen_alert(
        &self,
        owner: ProcessKey,
        proto: NetProto,
        port: u16,
    ) -> Option<AlertBrief> {
        let found = self.watch.listen_alert(owner, proto, port)?;
        let alert = self.watch.alert(found.id)?;
        self.existed(alert).then_some(found)
    }
    /// Alerts that touch a map link: its app and, for a stage-2 band, its
    /// destination; for a stage-1 band, its service. Dismissed ones are left out.
    pub(crate) fn link_alerts(
        &self,
        app: &str,
        service: &str,
        dest: Option<&str>,
    ) -> Vec<AlertBrief> {
        let name = norm(app);
        let found = (self.watch.alerts().iter())
            .filter(|alert| !alert.state.is_dismissed() && self.existed(alert))
            .filter(|alert| norm(&alert.actor.name) == name)
            .filter(|alert| match dest {
                Some(dest) => alert.dest.as_deref() == Some(dest),
                None => alert.service.as_deref() == Some(service),
            });
        top(found)
    }
}

/// The eight most severe, newest first.
fn top<'a>(found: impl Iterator<Item = &'a Alert>) -> Vec<AlertBrief> {
    let mut found: Vec<&Alert> = found.collect();
    found.sort_by(|a, b| (b.severity.cmp(&a.severity)).then_with(|| b.last_seen.cmp(&a.last_seen)));
    found.into_iter().take(BRIEFS_MAX).map(brief).collect()
}
