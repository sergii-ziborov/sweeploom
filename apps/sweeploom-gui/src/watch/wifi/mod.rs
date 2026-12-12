//! Wi-Fi deauthentication and disassociation warning (Watch 2). Frozen contract (W2-0). Package W2
//! fills in the bodies; the signatures below do not change.
//!
//! **Stub.** No listener starts and nothing is judged. The listener lives in `sweeploom-watchos`;
//! this module turns its events into findings (cause, shape, severity) on the UI side.
#![allow(dead_code)]

use std::collections::HashSet;
use std::time::SystemTime;

use eframe::egui;
#[cfg(test)]
use sweeploom_watchos::wifi::Stamped;
use sweeploom_watchos::wifi::{Backend, Options, Pmf, Security, Status};

use super::finding::Finding;

pub(crate) mod facts;
pub(crate) mod nets;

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
    visible: std::sync::Arc<std::sync::atomic::AtomicBool>,
    status: Option<Status>,
}

impl WifiWatch {
    /// A watcher that has not started anything.
    pub(crate) fn new(source: Source) -> Self {
        Self {
            source,
            enabled: false,
            visible: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            status: None,
        }
    }

    /// Start or stop the listener. `ctx` is repainted when events arrive.
    pub(crate) fn set_enabled(&mut self, on: bool, ctx: Option<&egui::Context>, opts: Options) {
        let _ = (ctx, opts);
        self.enabled = on;
    }

    /// The sink repaints only while the window is visible or in background mode.
    pub(crate) fn set_visible(&self, visible: bool) {
        self.visible
            .store(visible, std::sync::atomic::Ordering::Relaxed);
    }

    /// Judge what arrived since the last call.
    pub(crate) fn poll(
        &mut self,
        now: SystemTime,
        off: &HashSet<&'static str>,
    ) -> Vec<(Finding, WifiFacts)> {
        let _ = (now, off);
        Vec::new()
    }

    /// How the listener is doing.
    pub(crate) fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// The listener is switched on.
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }
}

#[cfg(test)]
#[path = "tests_contract.rs"]
mod tests;
