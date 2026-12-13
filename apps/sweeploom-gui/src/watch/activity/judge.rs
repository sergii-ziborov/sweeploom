//! One closed point: baselines, spikes, trends, the storm guard and `file.usb_bulk` (A.3-A.6).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_core::ProcessKey;
use sweeploom_watchos::sign::Signature;

use super::super::allow::Identity;
use super::super::book::Book;
use super::super::finding::{BLIND_RENAMES, Finding};
use super::super::memory::ms;
use super::super::places::Places;
use super::super::procs::{Proc, Procs};
use super::super::types::Severity;
use super::acc::{Closed, Hist, Row};
use super::baseline::{Bases, learn, pick, scale, y_of};
use super::detect::{self, Ask, Hit, Track};
use super::drives::Drives;
use super::files::Seen;
use super::series::{floor, learn_floor};
use super::shapes::{Esc, ShapeIn, escalate};
use super::words::{hhmm, removable, skipped, texts};
use super::{Metric, Settings};

/// So many apps spiking in one point is a burst (resume, scan, update).
pub(super) const STORM: usize = 8;
/// Apps younger than this are not judged.
const STARTUP: Duration = Duration::from_secs(60);

/// What a point is judged with.
pub(super) struct Ctx<'a> {
    pub now: SystemTime,
    pub procs: &'a Procs,
    pub places: &'a Places,
    pub book: &'a Book,
    pub off: &'a HashSet<&'static str>,
    pub settings: &'a Settings,
    pub slot: usize,
    pub seen: &'a Seen,
    pub drives: &'a Drives,
    pub snoozes: &'a HashMap<String, u64>,
    pub offset: i64,
    pub gap: f32,
    pub argv: &'a HashMap<ProcessKey, &'a [String]>,
}

/// Learned and transient state of the point judge.
#[derive(Debug, Default)]
pub(super) struct Brain {
    pub bases: Bases,
    pub hist: Hist,
    pub tracks: HashMap<(String, Metric), Track>,
    pub bulk: HashMap<String, (u8, Option<SystemTime>)>,
    pub status: Option<String>,
    pub nudges: Vec<ProcessKey>,
}

/// A hit that may become a finding.
pub(super) struct Cand<'a> {
    pub proc: &'a Proc,
    pub keys: Vec<ProcessKey>,
    pub metric: Metric,
    pub x: f32,
    pub hit: Hit,
    pub esc: Esc,
    pub warned: Option<u64>,
}

impl Brain {
    /// Judge one closed point.
    pub(super) fn point(&mut self, closed: &Closed, ctx: &Ctx<'_>) -> Vec<Finding> {
        let start_ms = ms(closed.start);
        let secs = closed
            .start
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let mut cands = Vec::new();
        let mut bulk = Vec::new();
        for row in &closed.rows {
            self.hist.push(&row.actor, secs, row.rates);
            let Some(proc) = ctx.procs.by_actor(&row.actor) else {
                continue;
            };
            let young = row
                .oldest
                .is_some_and(|t| ctx.now.duration_since(t).map_or(true, |age| age < STARTUP));
            if young {
                continue;
            }
            self.metrics(proc, row, start_ms, ctx, &mut cands);
            bulk.extend(self.usb_bulk(proc, row, closed, ctx));
        }
        self.hist.prune(secs);
        self.forget_gone(start_ms, ctx.now);
        self.storm(&mut cands, start_ms, ctx.offset);
        let mut out: Vec<Finding> = cands
            .into_iter()
            .map(|c| self.finding(c, closed, ctx))
            .collect();
        out.extend(bulk);
        out
    }

    fn metrics<'a>(
        &mut self,
        proc: &'a Proc,
        row: &Row,
        start_ms: u64,
        ctx: &Ctx<'_>,
        cands: &mut Vec<Cand<'a>>,
    ) {
        let unverified = matches!(proc.ident, Identity::Unverified);
        let drive = removable(proc, ctx);
        let signed_badly = proc.exe_c.as_deref().and_then(|e| ctx.drives.signature(e));
        let new_or_unsigned =
            proc.fresh || matches!(signed_badly, Some(Signature::Unsigned | Signature::Invalid));
        let mass_write = ctx.book.has_open(&row.actor, &|r| r == "file.mass_write");
        for metric in Metric::ALL {
            let x = row.rates[metric as usize];
            if !x.is_finite() {
                continue;
            }
            let f = floor(ctx.settings, metric);
            let s = scale(f);
            let esc = escalate(&ShapeIn {
                metric: Some(metric),
                rates: Some(&row.rates),
                docs_read: ctx.seen.docs_read(&row.actor, ctx.now),
                docs_write: ctx.seen.docs_write(&row.actor, ctx.now),
                mass_write,
                removable: drive.as_deref(),
                new_or_unsigned,
                unverified,
            });
            let bucket = self
                .bases
                .get(&row.actor, metric)
                .and_then(|b| pick(b, ctx.slot))
                .copied();
            let hist = self
                .hist
                .last(&row.actor, metric as usize, detect::TREND_POINTS);
            let ask = Ask {
                x,
                hist: &hist,
                base: bucket.as_ref(),
                s,
                floor: f,
                learn_floor: learn_floor(metric),
                sens: ctx.settings.sensitivity.thresholds(),
                escalated: esc.shaped || drive.is_some(),
                trend: ctx.settings.trend,
                horizon: f32::from(ctx.settings.horizon_min.clamp(1, 5)) * 2.0,
            };
            let track = self.tracks.entry((row.actor.clone(), metric)).or_default();
            let (hit, over) = detect::judge(track, &ask);
            if !over {
                learn(
                    self.bases.get_mut(&row.actor, metric, start_ms),
                    ctx.slot,
                    y_of(x, s),
                    start_ms,
                );
            }
            let snoozed = ctx
                .snoozes
                .get(&format!("{}|{}", row.actor, metric.id()))
                .is_some_and(|until| *until > start_ms);
            let Some(hit) = hit.filter(|_| !snoozed && !skipped(proc, metric)) else {
                continue;
            };
            let rule = if matches!(hit, Hit::Spike { .. }) {
                "app.spike"
            } else {
                "app.trend"
            };
            if ctx.off.contains(rule) || !detect::allowed(track, &hit, start_ms) {
                continue;
            }
            let warned = matches!(hit, Hit::Spike { .. })
                .then(|| detect::warned(track, start_ms))
                .flatten();
            cands.push(Cand {
                proc,
                keys: row.keys.clone(),
                metric,
                x,
                hit,
                esc,
                warned,
            });
        }
    }

    fn storm(&mut self, cands: &mut Vec<Cand<'_>>, start_ms: u64, offset: i64) {
        let spiking: HashSet<&str> = (cands.iter())
            .filter(|c| matches!(c.hit, Hit::Spike { .. }))
            .map(|c| c.proc.actor_key.as_str())
            .collect();
        if spiking.len() < STORM {
            return;
        }
        let n = spiking.len();
        cands.retain(|c| !matches!(c.hit, Hit::Spike { .. }) || c.esc.steps > 0);
        self.status = Some(format!(
            "Skipped a burst across {n} apps at {}",
            hhmm(start_ms, offset)
        ));
    }

    fn finding(&mut self, c: Cand<'_>, closed: &Closed, ctx: &Ctx<'_>) -> Finding {
        let mut severity = Severity::Low;
        for _ in 0..c.esc.steps {
            severity = severity.raised();
        }
        let (rule, title, first) = texts(&c, closed.elapsed, ctx);
        let mut lines = vec![first];
        if let Some(at) = c.warned {
            lines.push(format!(
                "Early warning raised at {} (app.trend)",
                hhmm(at, ctx.offset)
            ));
        }
        lines.extend(c.esc.lines.iter().cloned());
        lines.push(super::super::finding::cadence(ctx.gap));
        let nudge = (c.metric == Metric::Write && !c.proc.dev && !c.proc.system)
            || (c.metric == Metric::Read && !ctx.places.removable.is_empty());
        if nudge && rule == "app.spike" {
            self.nudges.extend(c.keys.iter().copied());
        }
        let finding = Finding::of(rule, severity, c.proc, ctx.procs, c.metric.id(), title)
            .evidence(ms(closed.start).to_string(), lines.join("; "));
        if c.metric == Metric::Write {
            finding.blind(BLIND_RENAMES)
        } else {
            finding
        }
    }
    /// Forget one app's baselines and tracks.
    pub(super) fn forget(&mut self, actor: &str) {
        self.bases.forget(actor);
        self.hist.forget(actor);
        self.tracks.retain(|(a, _), _| a != actor);
    }

    /// Drop the tracks and bulk counters of apps that left the history, once their cooldown
    /// is over, so the maps stay as small as the history (temp-folder installers come and go).
    fn forget_gone(&mut self, now_ms: u64, now: SystemTime) {
        let hist = &self.hist;
        let cool =
            |at: Option<u64>| at.is_some_and(|at| now_ms.saturating_sub(at) < detect::COOLDOWN_MS);
        self.tracks.retain(|(actor, _), t| {
            hist.ring(actor).is_some() || cool(t.spike_ms) || cool(t.trend_ms)
        });
        let ten = Duration::from_secs(600);
        self.bulk.retain(|actor, (_, at)| {
            hist.ring(actor).is_some() || at.is_some_and(|at| !super::files::old(now, at, ten))
        });
    }
}

#[cfg(test)]
#[path = "tests_judge.rs"]
mod tests;
