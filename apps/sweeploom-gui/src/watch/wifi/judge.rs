//! `net.wifi_deauth` shapes (B.4): unprot, frames, monitor, drops, twin, nopmf. Pure.

use std::time::{Duration, SystemTime};

use sweeploom_watchos::wifi::{Backend, Mac, Pmf, Security, Ssid, Stamped, Status};

use super::classify::Classifier;
use super::model::{Fired, Gone, Limits, Now, Out, Shape, keep_since, mins, weight};
use super::nets::{self, Nets};
use super::{Cause, DisconnectFact};
use crate::watch::types::Severity;

/// Frames rejected for lack of protection, in a minute.
const UNPROT: (usize, Duration) = (3, Duration::from_secs(60));
/// Frames seen on a monitor interface for our network, in 10 s.
const MONITOR: (usize, Duration) = (20, Duration::from_secs(10));
/// Reports of one link-up this close together are one join (wlanapi, the BSS query, the log).
const REFINE: Duration = Duration::from_secs(30);
/// A twin counts this long after a forced disconnect.
const TWIN: Duration = Duration::from_secs(120);

/// Judge state between events.
#[derive(Debug)]
pub(super) struct Judge {
    pub cls: Classifier,
    pub status: Option<Status>,
    pub names_hidden: bool,
    pub history: Vec<DisconnectFact>,
    pub now: Now,
    local: Option<Nets>,
    drops: Vec<SystemTime>,
    ap: Vec<(SystemTime, f32, Option<u16>, Option<Mac>)>,
    unprot: Vec<(SystemTime, Mac)>,
    monitor: Vec<SystemTime>,
    forced: Option<(SystemTime, Now)>,
}

impl Judge {
    /// A judge; `local` keeps its own networks (tests and fakes) instead of the app's.
    pub(super) fn new(local: bool) -> Self {
        Self {
            cls: Classifier::default(),
            status: None,
            names_hidden: false,
            history: Vec::new(),
            now: Now::default(),
            local: local.then(Nets::default),
            drops: Vec::new(),
            ap: Vec::new(),
            unprot: Vec::new(),
            monitor: Vec::new(),
            forced: None,
        }
    }

    fn nets<R>(&mut self, f: impl FnOnce(&mut Nets) -> R) -> R {
        match &mut self.local {
            Some(nets) => f(nets),
            None => f(&mut nets::shared()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)),
        }
    }

    /// The backend, once the listener said.
    pub(super) const fn backend(&self) -> Option<Backend> {
        self.cls.backend
    }

    /// Take one event.
    pub(super) fn feed(&mut self, stamped: &Stamped, limits: Limits) -> Vec<Fired> {
        let outs = self.cls.feed(stamped);
        outs.into_iter()
            .filter_map(|out| self.take(out, limits))
            .collect()
    }

    /// Settle what waited long enough.
    pub(super) fn settle(&mut self, now: SystemTime, limits: Limits) -> Vec<Fired> {
        let outs = self.cls.settle(now);
        outs.into_iter()
            .filter_map(|out| self.take(out, limits))
            .collect()
    }

    fn fired(&self, shape: Shape, severity: Severity, at: SystemTime) -> Fired {
        Fired::new(shape, severity, at, &self.now)
    }

    fn take(&mut self, out: Out, limits: Limits) -> Option<Fired> {
        match out {
            Out::Gone(gone, cause) => self.gone(&gone, cause, limits),
            Out::Frame {
                at,
                bssid,
                dropped,
                monitor,
                ..
            } => {
                if dropped {
                    self.unprot.push((at, bssid));
                    keep_since(&mut self.unprot, |x| x.0, at, UNPROT.1);
                    let fire = self.unprot.len() >= UNPROT.0;
                    let n = self.unprot.len();
                    fire.then(|| {
                        self.unprot.clear();
                        self.forced = Some((at, self.now.clone()));
                        Fired {
                            n,
                            mins: 1,
                            bssid: Some(bssid),
                            ..self.fired(Shape::Unprot, Severity::High, at)
                        }
                    })
                } else if monitor && Some(bssid) == self.now.bssid {
                    self.monitor.push(at);
                    keep_since(&mut self.monitor, |x| *x, at, MONITOR.1);
                    let n = self.monitor.len();
                    (n >= MONITOR.0).then(|| {
                        self.monitor.clear();
                        self.forced = Some((at, self.now.clone()));
                        Fired {
                            n,
                            bssid: Some(bssid),
                            ..self.fired(Shape::Monitor, Severity::High, at)
                        }
                    })
                } else {
                    None
                }
            }
            Out::Join {
                at,
                iface,
                ssid,
                bssid,
                security,
                pmf,
            } => self.join(at, iface, ssid, bssid, security, pmf, limits),
            Out::Status(status) => {
                self.names_hidden |= matches!(status, Status::NamesHidden(_));
                self.status = Some(status);
                None
            }
        }
    }

    fn gone(&mut self, gone: &Gone, cause: Cause, limits: Limits) -> Option<Fired> {
        let fact = DisconnectFact {
            at: gone.at,
            cause,
            reason: gone.reason,
            signal: gone.signal,
            frames: gone.frames,
        };
        self.history.push(fact);
        if self.history.len() > 10 {
            self.history.remove(0);
        }
        // A drop is judged after it settles; by then the link may already be back. Its
        // reports must keep refining that link, and it is no "before" for a twin.
        let back = self.now.up && self.now.since.is_some_and(|since| since > gone.at);
        self.now.up &= back;
        if !matches!(cause, Cause::ApFrames | Cause::Unexplained) {
            return None;
        }
        if !back {
            self.forced = Some((gone.at, self.now.clone()));
        }
        let count = usize::from(limits.drops.0.max(1));
        let span = Duration::from_secs(u64::from(limits.drops.1.max(1)) * 60);
        if cause == Cause::Unexplained {
            self.drops.push(gone.at);
            keep_since(&mut self.drops, |x| *x, gone.at, span);
            if self.drops.len() < count {
                return None;
            }
            let (n, first) = (self.drops.len(), self.drops[0]);
            self.drops.clear();
            let base = self.fired(Shape::Drops, Severity::Medium, gone.at);
            return Some(Fired {
                n,
                mins: mins(first, gone.at),
                bssid: gone.bssid,
                ..base
            });
        }
        self.ap
            .push((gone.at, weight(gone.reason), gone.reason, gone.bssid));
        keep_since(&mut self.ap, |x| x.0, gone.at, span);
        let total: f32 = self.ap.iter().map(|x| x.1).sum();
        if total < f32::from(limits.drops.0.max(1)) {
            return None;
        }
        let (n, first) = (self.ap.len(), self.ap[0].0);
        let reason = self.ap.iter().rev().find_map(|x| x.2);
        let bssid = self.ap.iter().rev().find_map(|x| x.3);
        self.ap.clear();
        let forged = self.now.pmf == Pmf::Off && matches!(reason, Some(6 | 7));
        let high = total >= 2.0 * f32::from(limits.drops.0.max(1)) || forged;
        let severity = if high {
            Severity::High
        } else {
            Severity::Medium
        };
        let base = self.fired(Shape::Frames, severity, gone.at);
        Some(Fired {
            n,
            mins: mins(first, gone.at),
            reason,
            bssid,
            ..base
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn join(
        &mut self,
        at: SystemTime,
        iface: String,
        ssid: Option<Ssid>,
        bssid: Option<Mac>,
        security: Security,
        pmf: Pmf,
        limits: Limits,
    ) -> Option<Fired> {
        let fresh =
            (self.now.since).is_some_and(|t| at.duration_since(t).is_ok_and(|d| d <= REFINE));
        let same = self.now.iface == iface && (bssid.is_none() || bssid == self.now.bssid);
        let refine = self.now.up && fresh && same;
        let ssid = ssid.or_else(|| refine.then(|| self.now.ssid.clone()).flatten());
        let key = ssid
            .as_ref()
            .map_or_else(|| iface.as_bytes().to_vec(), |s| s.0.clone());
        let hashed = if ssid.is_some() { bssid } else { None };
        let ms = crate::watch::memory::ms(at);
        // One link, one verdict: of Windows' three reports of a join (ACM, the RSN element, the
        // log's words) the first known security counts; a later, coarser one is no downgrade.
        let settled = refine && self.now.security.is_some();
        let security = if settled { Security::Unknown } else { security };
        let join = self.nets(|nets| {
            let join = nets.join(&key, hashed, security, pmf, ms);
            if refine {
                nets.unjoin(&key);
            }
            join
        });
        let before = self.now.clone();
        self.now = Now {
            iface,
            ssid,
            bssid: bssid.or(if refine { before.bssid } else { None }),
            security: (security != Security::Unknown)
                .then_some(security)
                .or(before.security.filter(|_| refine)),
            pmf: if pmf == Pmf::Unknown && refine {
                before.pmf
            } else {
                pmf
            },
            up: true,
            since: if refine { before.since } else { Some(at) },
        };
        let forced = self
            .forced
            .as_ref()
            .filter(|(t, _)| at.duration_since(*t).is_ok_and(|d| d <= TWIN));
        if let Some((_, was)) = forced {
            let was = was.clone();
            let weaker = join
                .weaker
                .or(join.pmf_lost.then_some((security, security)));
            if weaker.is_some() || join.new_bssid {
                self.forced = None;
                let severity = if weaker.is_some() {
                    Severity::High
                } else {
                    Severity::Medium
                };
                let base = self.fired(Shape::Twin, severity, at);
                return Some(Fired {
                    bssid: was.bssid,
                    after: self.now.bssid,
                    security: weaker,
                    local_twin: join.local_twin,
                    ..base
                });
            }
        }
        if limits.pmf_note && join.note_pmf && join.joins >= 3 {
            self.nets(|nets| nets.noted(&key));
            return Some(self.fired(Shape::NoPmf, Severity::Low, at));
        }
        None
    }
}

#[cfg(test)]
#[path = "tests_judge.rs"]
mod tests;
