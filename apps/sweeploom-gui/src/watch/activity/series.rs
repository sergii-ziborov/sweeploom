//! The chart data of one app and metric, the words for rates, and what the alert detail can see.
//!
//! The detail card gets only the alert (frozen W2-0 hook), so the engine mirrors the charts and the
//! Wi-Fi facts of open alerts into a UI-thread [`Shown`], and the card's buttons queue [`Cmd`]s that
//! the next tick applies. Engine and UI run on the same thread; tests each get their own copy.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;
use sweeploom_watchos::wifi::Status;

use super::acc::Hist;
use super::baseline::{Bases, pick, x_of};
use super::detect::line;
use super::{Activity, Metric, Series, Settings, Touched};
use crate::watch::finding::Finding;
use crate::watch::memory::ms;
use crate::watch::types::AlertId;
use crate::watch::wifi::WifiFacts;

/// Charts kept for open alerts.
const MAX_CHARTS: usize = 64;

/// Learning floor per metric; `None`: never alone while learning.
pub(super) const fn learn_floor(metric: Metric) -> Option<f32> {
    match metric {
        Metric::Cpu | Metric::Down => None,
        Metric::Read | Metric::Write => Some(200.0),
        Metric::Up => Some(20.0),
        Metric::Conns => Some(300.0),
        Metric::Kids => Some(60.0),
    }
}

/// The floor of a metric in the settings.
pub(super) const fn floor(settings: &Settings, metric: Metric) -> f32 {
    let f = &settings.floors;
    match metric {
        Metric::Cpu => f.cpu,
        Metric::Read => f.read,
        Metric::Write => f.write,
        Metric::Up => f.up,
        Metric::Down => f.down,
        Metric::Conns => f.conns,
        Metric::Kids => f.kids,
    }
}

/// A rate in words: `180 %`, `182 MB/s`, `4.2 MB/s`, `45/min`.
pub(crate) fn value(metric: Metric, x: f32) -> String {
    match metric {
        Metric::Cpu => format!("{x:.0} %"),
        Metric::Conns | Metric::Kids => format!("{x:.0}/min"),
        _ if x >= 10.0 => format!("{x:.0} MB/s"),
        _ => format!("{x:.1} MB/s"),
    }
}

/// The 30-minute series of one app and metric, with the band and the spike line.
pub(super) fn series(
    hist: &Hist,
    bases: &Bases,
    settings: &Settings,
    actor: &str,
    metric: Metric,
    slot: usize,
) -> Option<Series> {
    let ring = hist.ring(actor)?;
    let at = metric as usize;
    let points: Vec<(f64, f32)> = (ring.iter())
        .filter(|(_, rates)| rates[at].is_finite())
        .map(|(secs, rates)| (*secs, rates[at]))
        .collect();
    if points.is_empty() {
        return None;
    }
    let f = floor(settings, metric);
    let s = super::baseline::scale(f);
    let base = bases.get(actor, metric).and_then(|b| pick(b, slot));
    let (typical, band, spike) = match base {
        Some(bucket) => {
            let (spike, typical) = line(bucket, s, f, settings.sensitivity.thresholds());
            let sd = bucket.sd();
            let band = (x_of(bucket.mu - sd, s).max(0.0), x_of(bucket.mu + sd, s));
            (typical, band, spike)
        }
        None => (0.0, (0.0, 0.0), learn_floor(metric).unwrap_or(f)),
    };
    Some(Series {
        points,
        typical,
        band,
        line: spike,
    })
}

/// What a button of the alert card asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cmd {
    /// Snooze one metric of one app for this long.
    Snooze(String, Metric, Duration),
    /// Drop the baselines of one app, or of every app.
    Relearn(Option<String>),
}

/// What the detail card and the Rules tab can read without the engine.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    /// Chart of each open activity alert: actor key, metric and series.
    pub series: HashMap<AlertId, (String, Metric, Series)>,
    /// Network facts of each open Wi-Fi alert.
    pub facts: HashMap<AlertId, WifiFacts>,
    /// How the Wi-Fi listener is doing.
    pub wifi: Option<Status>,
    /// Commands from the card, applied at the next tick.
    pub cmds: Vec<Cmd>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
}

/// Read or change what is shown.
pub(crate) fn shown<R>(f: impl FnOnce(&mut Shown) -> R) -> R {
    SHOWN.with(|cell| f(&mut cell.borrow_mut()))
}

/// Forget the charts and facts (Clear alert history).
pub(super) fn clear_shown() {
    shown(|s| {
        s.series.clear();
        s.facts.clear();
    });
}

impl Activity {
    /// Snooze one metric of one app until `until`.
    pub(crate) fn snooze(&mut self, actor_key: &str, metric: Metric, until: SystemTime) {
        let key = format!("{actor_key}|{}", metric.id());
        self.snoozes.insert(key, ms(until));
        self.saver.dirty = true;
    }

    /// "Relearn this app's normal": drop its baselines. `None`: every app.
    pub(crate) fn relearn(&mut self, actor_key: Option<&str>) {
        match actor_key {
            Some(actor) => self.brain.forget(actor),
            None => {
                self.brain.bases = super::baseline::Bases::default();
                self.brain.tracks.clear();
            }
        }
        self.saver.dirty = true;
    }

    /// The settings.
    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    /// What the last file batch saw per app.
    pub(crate) fn on_files(&mut self, extra: &[(ProcessKey, Touched)], now: SystemTime) {
        let windows = cfg!(windows);
        for (key, touched) in extra {
            let Some(actor) = self.actors.get(key) else {
                continue;
            };
            for (root, _) in &touched.removable {
                self.drives.want_root(root, windows);
            }
            let mut canon = touched.clone();
            for (root, _) in &mut canon.removable {
                *root = crate::watch::places::canon_str(root, windows);
            }
            self.seen.add(actor, canon, now);
        }
    }

    /// Keep the Wi-Fi facts of an alert (dropped with the alert).
    pub(crate) fn keep_facts(&mut self, id: AlertId, facts: WifiFacts) {
        self.facts.insert(id, facts);
        self.saver.dirty = true;
        self.sync_facts();
    }

    /// The Wi-Fi facts of an alert.
    pub(crate) fn facts(&self, id: AlertId) -> Option<&WifiFacts> {
        self.facts.get(&id)
    }

    /// Mirror the facts for the card.
    pub(super) fn sync_facts(&self) {
        let facts = self.facts.clone();
        shown(|s| s.facts = facts);
    }

    /// Remember which app and metric each new activity alert is about, and refresh the charts.
    pub(super) fn chart(&mut self, found: &[Finding]) {
        for finding in found.iter().filter(|f| f.rule.starts_with("app.")) {
            let Some(metric) = Metric::ALL.into_iter().find(|m| m.id() == finding.target) else {
                continue;
            };
            let id = AlertId::new(finding.rule, &finding.actor_key, &finding.target);
            if self.charts.len() < MAX_CHARTS || self.charts.contains_key(&id) {
                self.charts.insert(id, (finding.actor_key.clone(), metric));
            }
        }
        let mut charts = HashMap::new();
        for (id, (actor, metric)) in &self.charts {
            if let Some(series) = self.series(actor, *metric) {
                charts.insert(*id, (actor.clone(), *metric, series));
            }
        }
        shown(|s| s.series = charts);
    }

    /// Apply what the card asked for. True when something changed.
    pub(super) fn run_commands(&mut self, now: SystemTime) -> bool {
        let cmds = shown(|s| std::mem::take(&mut s.cmds));
        let any = !cmds.is_empty();
        for cmd in cmds {
            match cmd {
                Cmd::Snooze(actor, metric, span) => self.snooze(&actor, metric, now + span),
                Cmd::Relearn(actor) => self.relearn(actor.as_deref()),
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_read_well() {
        assert_eq!(value(Metric::Write, 182.4), "182 MB/s");
        assert_eq!(value(Metric::Read, 4.23), "4.2 MB/s");
        assert_eq!(value(Metric::Cpu, 180.0), "180 %");
        assert_eq!(value(Metric::Conns, 45.2), "45/min");
        assert_eq!(learn_floor(Metric::Cpu), None);
        assert_eq!(floor(&Settings::default(), Metric::Up), 1.0);
    }

    #[test]
    fn card_commands_reach_the_engine_at_the_next_tick() {
        let mut activity = Activity::new(None);
        let span = Duration::from_secs(3600);
        shown(|s| {
            s.cmds
                .push(Cmd::Snooze("c:\\a.exe".into(), Metric::Write, span))
        });
        assert!(activity.run_commands(SystemTime::UNIX_EPOCH));
        assert_eq!(activity.snoozes.get("c:\\a.exe|write"), Some(&3_600_000));
        assert!(!activity.run_commands(SystemTime::UNIX_EPOCH));
    }
}
