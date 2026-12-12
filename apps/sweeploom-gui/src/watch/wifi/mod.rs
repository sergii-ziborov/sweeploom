//! Wi-Fi deauthentication and disassociation warning (Watch 2). Frozen contract (W2-0). Package W2
//! fills in the bodies; the signatures below do not change.
//!
//! The listener lives in `sweeploom-watchos`; this module turns its events into findings (cause,
//! shape, severity) on the UI side. Events queue on a bounded channel; `poll` judges them on the
//! engine tick, so the listener thread never waits on the UI.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use crossbeam_channel::{Receiver, Sender, TrySendError};

use eframe::egui;
use sweeploom_watchos::wifi::{Backend, Handle, Options, Pmf, Security, Stamped, Status};

use super::finding::Finding;

mod classify;
pub(crate) mod facts;
mod judge;
mod model;
pub(crate) mod nets;
pub(crate) mod report;

use judge::Judge;
use model::Limits;

/// Queued events; more are counted as lost.
const QUEUE: usize = 1024;

static LIMITS: Mutex<Limits> = Mutex::new(Limits {
    drops: (3, 10),
    pmf_note: true,
});

fn limits() -> Limits {
    *LIMITS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Rules settings the judge reads (set by the activity side, which stores them).
pub(crate) fn set_limits(drops: (u8, u8), pmf_note: bool) {
    *LIMITS.lock().unwrap_or_else(PoisonError::into_inner) = Limits { drops, pmf_note };
}

/// Judge a scripted list at once: the Wi-Fi fixtures of the shots and the demo list.
#[cfg(debug_assertions)]
pub(crate) fn judge_list(events: &[Stamped], now: SystemTime) -> Vec<(Finding, WifiFacts)> {
    let mut judge = Judge::new(true);
    let limits = Limits {
        drops: (3, 10),
        pmf_note: false,
    };
    let mut fired = Vec::new();
    for event in events {
        fired.extend(judge.feed(event, limits));
    }
    fired.extend(judge.settle(now, limits));
    fired.iter().map(|f| report::report(f, &judge)).collect()
}

/// Where Wi-Fi events come from.
pub(crate) enum Source {
    /// The OS listener of `sweeploom-watchos`.
    Os,
    /// Nothing: tests, the inert engine and the App Store edition.
    None,
    /// A scripted list, played once.
    #[cfg(test)]
    Fake(Vec<Stamped>),
}

/// Why a disconnect happened, as far as it can be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// This computer (user, profile, policy, sleep or radio) ended it.
    Local,
    /// A move to another access point of the same network.
    Roam,
    /// The signal was weak.
    WeakSignal,
    /// The access point ended it (frames, with the reason).
    ApFrames,
    /// Nothing explains it.
    Unexplained,
}

/// One disconnect in the card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DisconnectFact {
    /// When.
    pub at: SystemTime,
    /// Why.
    pub cause: Cause,
    /// 802.11 reason code, when known.
    pub reason: Option<u16>,
    /// Signal quality just before, 0 to 100.
    pub signal: Option<u8>,
    /// Frames counted (Linux).
    pub frames: u32,
}

/// The "Network at the time" card of one alert (B.5 of the spec). Kept in `watch-w2.json`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WifiFacts {
    /// Network name; `None` when the OS hides it.
    pub ssid: Option<String>,
    /// Interface.
    pub iface: String,
    /// Which listener saw it.
    pub backend: Option<Backend>,
    /// Access point before, as text.
    pub bssid_before: Option<String>,
    /// That address is locally administered.
    pub before_local: bool,
    /// Access point after (twin).
    pub bssid_after: Option<String>,
    /// Security before.
    pub security_before: Option<Security>,
    /// Security after.
    pub security_after: Option<Security>,
    /// Frame protection.
    pub pmf: Pmf,
    /// Where `pmf` came from, in words.
    pub pmf_from: &'static str,
    /// The last 10 disconnects.
    pub disconnects: Vec<DisconnectFact>,
    /// What the OS hides here, as `BLIND_*` text.
    pub hidden: Vec<&'static str>,
}

/// The Wi-Fi side of Watch.
pub(crate) struct WifiWatch {
    source: Source,
    enabled: bool,
    visible: Arc<AtomicBool>,
    status: Option<Status>,
    opts: Options,
    rx: Option<Receiver<Stamped>>,
    handle: Option<Handle>,
    lost: Arc<AtomicU32>,
    judge: Judge,
}

impl WifiWatch {
    /// A watcher that has not started anything.
    pub(crate) fn new(source: Source) -> Self {
        let local = !matches!(source, Source::Os);
        Self {
            source,
            enabled: false,
            visible: Arc::new(AtomicBool::new(false)),
            status: None,
            opts: Options::default(),
            rx: None,
            handle: None,
            lost: Arc::new(AtomicU32::new(0)),
            judge: Judge::new(local),
        }
    }

    fn sink(
        &self,
        tx: Sender<Stamped>,
        ctx: Option<&egui::Context>,
    ) -> sweeploom_watchos::wifi::Sink {
        let (visible, lost, ctx) = (self.visible.clone(), self.lost.clone(), ctx.cloned());
        Box::new(move |event| {
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                lost.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(ctx) = ctx.as_ref().filter(|_| visible.load(Ordering::Relaxed)) {
                ctx.request_repaint();
            }
        })
    }

    /// Start or stop the listener. `ctx` is repainted when events arrive.
    pub(crate) fn set_enabled(&mut self, on: bool, ctx: Option<&egui::Context>, opts: Options) {
        let running = self.rx.is_some();
        if on == self.enabled && opts == self.opts && running == on {
            return;
        }
        (self.enabled, self.opts) = (on, opts);
        self.handle = None;
        self.rx = None;
        if !on {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(QUEUE);
        match &self.source {
            Source::Os => match sweeploom_watchos::wifi::start(opts, self.sink(tx, ctx)) {
                Ok(handle) => self.handle = Some(handle),
                Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                    self.status = Some(Status::Unsupported);
                }
                Err(e) => self.status = Some(Status::Failed(e.to_string())),
            },
            Source::None => {}
            #[cfg(test)]
            Source::Fake(events) => {
                for event in events.iter().take(QUEUE) {
                    let _ = tx.try_send(event.clone());
                }
            }
        }
        self.rx = Some(rx);
    }

    /// The sink repaints only while the window is visible or in background mode. Contract API with
    /// no caller yet, like `status` and `is_enabled`.
    #[allow(dead_code)]
    pub(crate) fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Relaxed);
    }

    /// Judge what arrived since the last call.
    pub(crate) fn poll(
        &mut self,
        now: SystemTime,
        off: &HashSet<&'static str>,
    ) -> Vec<(Finding, WifiFacts)> {
        let limits = limits();
        let mut fired = Vec::new();
        if let Some(rx) = &self.rx {
            for event in rx.try_iter() {
                fired.extend(self.judge.feed(&event, limits));
            }
        }
        fired.extend(self.judge.settle(now, limits));
        let lost = self.lost.swap(0, Ordering::Relaxed);
        self.status = if lost > 0 {
            Some(Status::Dropped(lost))
        } else {
            self.judge.status.clone().or(self.status.take())
        };
        let status = self.status.clone();
        crate::watch::activity::shown(|s| s.wifi = status);
        if off.contains(report::RULE) {
            return Vec::new();
        }
        fired
            .iter()
            .map(|f| report::report(f, &self.judge))
            .collect()
    }

    /// How the listener is doing.
    #[allow(dead_code)]
    pub(crate) fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// The listener is switched on.
    #[allow(dead_code)]
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }
}
#[cfg(test)]
#[path = "tests_contract.rs"]
mod tests;
