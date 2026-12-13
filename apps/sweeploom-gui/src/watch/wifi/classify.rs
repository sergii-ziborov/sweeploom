//! One cause per disconnect (B.4 of the spec). A `Disconnected` waits up to [`SETTLE`] for
//! follow-ups (the event-log copy on Windows, a frame, a roam), then gets the first cause that
//! matches: Local, Roam, Weak signal, AP frames, Unexplained. Pure: events carry their own time.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use sweeploom_watchos::wifi::{Backend, Event, Mac, Ssid, Stamped, Status};

use super::Cause;
use super::model::{Gone, Out};

/// How long a disconnect waits for follow-ups.
pub(super) const SETTLE: Duration = Duration::from_secs(5);
/// Sleep, radio off, roam or Windows' own `disconnecting` this close before count.
const BEFORE: Duration = Duration::from_secs(10);
/// A signal reading older than this says nothing.
const SIGNAL_AGE: Duration = Duration::from_secs(30);
/// Windows reason codes of this computer ending it: user cancelled, user denied, profile changed,
/// auto connection not allowed.
const LOCAL_CODES: [u32; 4] = [229_377, 163_844, 163_852, 524_314];

/// The link of one interface.
#[derive(Clone, Debug, Default)]
struct Link {
    ssid: Option<Ssid>,
    bssid: Option<Mac>,
}

/// Recent context and the disconnects that settle.
#[derive(Debug, Default)]
pub(super) struct Classifier {
    pub backend: Option<Backend>,
    own: HashMap<String, Mac>,
    links: HashMap<String, Link>,
    signal: Option<(SystemTime, u8)>,
    local: Option<SystemTime>,
    disconnecting: Option<SystemTime>,
    roam: Option<SystemTime>,
    frames: Vec<(SystemTime, Mac, Option<u16>)>,
    pending: Vec<Gone>,
}

fn within(at: Option<SystemTime>, now: SystemTime, span: Duration) -> bool {
    at.is_some_and(|t| now.duration_since(t).is_ok_and(|d| d <= span))
}

impl Classifier {
    /// The cause of a settled disconnect, first match wins.
    pub(super) fn cause(&self, gone: &Gone) -> Cause {
        // The log's small codes (5: a policy turned auto connect off) are in their own space
        // and all mean this computer; the text is localized, so it is only a fallback.
        let local_code = (gone.os_code.iter().chain(&gone.log_code))
            .any(|c| LOCAL_CODES.contains(c))
            || gone.log_code.is_some_and(|c| (1..0x1_0000).contains(&c));
        let policy = (gone.os_text.as_deref()).is_some_and(|t| t.to_lowercase().contains("policy"));
        let linux = matches!(
            self.backend,
            Some(Backend::LinuxNl80211 | Backend::LinuxNl80211Monitor)
        );
        let weak_below = if matches!(self.backend, Some(Backend::WindowsWlan)) {
            25
        } else {
            40
        };
        if gone.by_ap == Some(false)
            || gone.sa_own
            || gone.windows_first
            || local_code
            || policy
            || gone.local_before
        {
            Cause::Local
        } else if gone.roam {
            Cause::Roam
        } else if !linux && gone.signal.is_some_and(|q| q < weak_below) {
            Cause::WeakSignal
        } else if gone.by_ap == Some(true) || gone.frames > 0 {
            Cause::ApFrames
        } else {
            Cause::Unexplained
        }
    }

    /// Settle every disconnect older than [`SETTLE`] at `now`.
    pub(super) fn settle(&mut self, now: SystemTime) -> Vec<Out> {
        let (done, keep): (Vec<Gone>, Vec<Gone>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|g| now.duration_since(g.at).is_ok_and(|d| d > SETTLE));
        self.pending = keep;
        let old = now.checked_sub(BEFORE).unwrap_or(now);
        self.frames.retain(|(at, ..)| *at >= old);
        done.into_iter()
            .map(|gone| {
                let cause = self.cause(&gone);
                Out::Gone(Box::new(gone), cause)
            })
            .collect()
    }

    /// Take one event.
    pub(super) fn feed(&mut self, stamped: &Stamped) -> Vec<Out> {
        let at = stamped.at;
        let mut out = self.settle(at);
        match &stamped.event {
            Event::Connected {
                iface,
                ssid,
                bssid,
                security,
                pmf,
            } => {
                let link = self.links.entry(iface.clone()).or_default();
                link.ssid = ssid.clone().or(link.ssid.take());
                link.bssid = bssid.or(link.bssid);
                let (iface, ssid, bssid) = (iface.clone(), ssid.clone(), *bssid);
                out.push(Out::Join {
                    at,
                    iface,
                    ssid,
                    bssid,
                    security: *security,
                    pmf: *pmf,
                });
            }
            Event::Disconnecting { iface } => {
                // After the drop it says nothing: Windows did not start it.
                if !self.pending.iter().any(|g| g.iface == *iface) {
                    self.disconnecting = Some(at);
                }
            }
            Event::Disconnected {
                iface,
                bssid,
                by_ap,
                reason,
                os_code,
                os_text,
            } => {
                self.disconnected(
                    at,
                    iface,
                    *bssid,
                    *by_ap,
                    *reason,
                    *os_code,
                    os_text.clone(),
                );
            }
            Event::Roam { iface, .. } => {
                self.roam = Some(at);
                self.pending
                    .iter_mut()
                    .filter(|g| g.iface == *iface)
                    .for_each(|g| g.roam = true);
            }
            Event::Mgmt {
                iface,
                frame,
                sa,
                bssid,
                reason,
                unprotected_dropped,
                monitor,
                ..
            } => {
                if !unprotected_dropped && !monitor {
                    self.frame(at, iface, *sa, *bssid, *reason);
                }
                let (dropped, monitor) = (*unprotected_dropped, *monitor);
                out.push(Out::Frame {
                    at,
                    frame: *frame,
                    bssid: *bssid,
                    reason: *reason,
                    dropped,
                    monitor,
                });
            }
            Event::Signal { quality, .. } => self.signal = Some((at, *quality)),
            Event::Radio { on: false, .. } | Event::Power { sleeping: true } => {
                self.local = Some(at)
            }
            Event::Radio { .. } | Event::Power { .. } => {}
            Event::Own { iface, mac } => {
                self.own.insert(iface.clone(), *mac);
            }
            Event::Status(status) => {
                if let Status::Listening(backend) = status {
                    self.backend = Some(*backend);
                }
                out.push(Out::Status(status.clone()));
            }
        }
        out
    }

    fn frame(&mut self, at: SystemTime, iface: &str, sa: Mac, bssid: Mac, reason: Option<u16>) {
        let own = self.own.get(iface).copied();
        if let Some(gone) = self.pending.iter_mut().find(|g| g.iface == iface) {
            if Some(sa) == own {
                gone.sa_own = true;
            } else if gone.bssid.is_none_or(|b| b == bssid) {
                gone.frames += 1;
                gone.reason = gone.reason.or(reason);
            }
            return;
        }
        let sa = if Some(sa) == own { Mac([0; 6]) } else { sa };
        self.frames.push((at, sa, reason));
    }

    #[allow(clippy::too_many_arguments)]
    fn disconnected(
        &mut self,
        at: SystemTime,
        iface: &str,
        bssid: Option<Mac>,
        by_ap: Option<bool>,
        reason: Option<u16>,
        os_code: Option<u32>,
        os_text: Option<String>,
    ) {
        if let Some(gone) = self.pending.iter_mut().find(|g| g.iface == iface) {
            gone.bssid = gone.bssid.or(bssid);
            gone.by_ap = gone.by_ap.or(by_ap);
            gone.reason = gone.reason.or(reason);
            gone.os_code = gone.os_code.or(os_code);
            if os_text.is_some() {
                gone.log_code = gone.log_code.or(os_code);
            }
            gone.os_text = gone.os_text.take().or(os_text);
            return;
        }
        let link = self.links.remove(iface).unwrap_or_default();
        let bssid = bssid.or(link.bssid);
        let mine: Vec<_> = (self.frames.iter())
            .filter(|(t, sa, _)| within(Some(*t), at, SETTLE) && bssid.is_none_or(|b| b == *sa))
            .collect();
        let own_frame =
            (self.frames.iter()).any(|(t, sa, _)| within(Some(*t), at, SETTLE) && sa.0 == [0; 6]);
        // Windows tells the quality on connect and then only when it changes: its last
        // reading holds until the next one. Elsewhere readings stream, so an old one is stale.
        let windows = matches!(self.backend, Some(Backend::WindowsWlan));
        let signal = self
            .signal
            .filter(|(t, _)| windows || within(Some(*t), at, SIGNAL_AGE))
            .map(|(_, q)| q);
        self.pending.push(Gone {
            at,
            iface: iface.to_owned(),
            ssid: link.ssid,
            bssid,
            by_ap,
            reason: reason.or_else(|| mine.iter().find_map(|(_, _, r)| *r)),
            os_code,
            log_code: os_code.filter(|_| os_text.is_some()),
            os_text,
            windows_first: within(self.disconnecting.take(), at, BEFORE),
            sa_own: own_frame,
            frames: u32::try_from(mine.len()).unwrap_or(u32::MAX),
            roam: within(self.roam, at, BEFORE),
            local_before: within(self.local, at, BEFORE),
            signal,
        });
    }
}

#[cfg(test)]
#[path = "tests_classify.rs"]
mod tests;
