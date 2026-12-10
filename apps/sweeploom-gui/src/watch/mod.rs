//! Watch: alerts for suspicious traffic, apps and file access.
//!
//! This is the contract module (spec W.6). The types are complete, so the
//! Sankey node modal and the layout package can use them. The behavior is a
//! stub: no marks, no alerts, no sampling. The engine package fills it in.
// Stub phase: the engine and UI are not wired in yet.
#![allow(dead_code, unused_imports)]

use std::time::{Duration, SystemTime};

use eframe::egui;
use sweeploom_core::ProcessKey;
use sweeploom_platform::UserLocations;
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::nav::{Dest, Nav};
use crate::prefs::Prefs;
use crate::top_tabs::{Badge, TabKey, TopTab};

mod catalog;
mod hooks;
mod types;

pub(crate) use catalog::{Needs, RULES, Rule, by_id};
pub(crate) use hooks::{open_alert, pick_tab, settings_row, sidebar_badge, toast, top_tabs, ui};
pub(crate) use types::{
    Actor, Alert, AlertId, AlertState, Evidence, Family, Mute, ProcessCard, Severity,
};

/// How many alerts a marker stands for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    /// Highest severity among them.
    pub severity: Severity,
    /// How many.
    pub count: usize,
}

/// One alert, as a list of markers shows it.
#[derive(Clone, Debug)]
pub(crate) struct AlertBrief {
    /// Id for `open_alert`.
    pub id: AlertId,
    /// Severity.
    pub severity: Severity,
    /// Title.
    pub title: String,
    /// Latest observation.
    pub last_seen: SystemTime,
}

/// What `alerts_for` is asked about.
pub(crate) enum Query<'a> {
    /// One app by name.
    App(&'a str),
    /// These processes.
    Process(&'a [ProcessKey]),
    /// A destination group.
    Dest(&'a str),
    /// A service label such as "HTTPS".
    Service(&'a str),
}

/// Header tabs of the Watch screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum WatchView {
    /// The alert list and detail.
    #[default]
    Alerts,
    /// Settings, catalog and mutes.
    Rules,
    /// Known vulnerabilities from OSV (the former Advisories screen).
    Packages,
}

/// What a sample covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleKind {
    /// The full live sample.
    Full,
    /// A light sample taken only for Watch.
    WatchOnly,
    /// A light sample taken while hidden in the tray.
    Background,
}

/// Facts about the sample that goes with every `on_sample` call.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SampleInfo {
    /// Per-connection byte counts are available.
    pub bytes: bool,
    /// Nominal gap between samples.
    pub cadence: Duration,
    /// Which path took it.
    pub kind: SampleKind,
}

/// What the window is doing, for file checks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TickGate {
    /// The window is visible.
    pub visible: bool,
    /// The window has focus.
    pub focused: bool,
    /// The Inspector is open (it owns the handle walk).
    pub inspector_open: bool,
}

/// The engine and its state. Private until the engine package lands.
pub(crate) struct Watch {
    inert: bool,
    view: WatchView,
    selected: Option<AlertId>,
    alerts: Vec<Alert>,
}

impl Watch {
    /// Load `watch.json`. The App Store edition is inert. P0: always inert.
    pub(crate) fn new(_locations: &UserLocations) -> Self {
        Self::inert()
    }

    /// No evaluation, no files, no persistence: tests and the App Store edition.
    pub(crate) fn inert() -> Self {
        Self {
            inert: true,
            view: WatchView::default(),
            selected: None,
            alerts: Vec::new(),
        }
    }

    /// The tab the Watch screen shows.
    pub(crate) fn view(&self) -> WatchView {
        self.view
    }

    /// Switch tab.
    pub(crate) fn set_view(&mut self, view: WatchView) {
        self.view = view;
    }

    /// The alert open in the detail.
    pub(crate) fn selected(&self) -> Option<AlertId> {
        self.selected
    }

    /// Marker for an app. Stub: none.
    pub(crate) fn mark_app(&self, _name: &str) -> Option<Mark> {
        None
    }

    /// Marker for a process. Stub: none.
    pub(crate) fn mark_process(&self, _key: ProcessKey) -> Option<Mark> {
        None
    }

    /// Marker for a destination group. Stub: none.
    pub(crate) fn mark_dest(&self, _group: &str) -> Option<Mark> {
        None
    }

    /// Marker for a service label. Stub: none.
    pub(crate) fn mark_service(&self, _label: &str) -> Option<Mark> {
        None
    }

    /// Marker for one connection. Stub: none.
    pub(crate) fn mark_flow(
        &self,
        _owner: ProcessKey,
        _remote: Option<std::net::SocketAddr>,
    ) -> Option<Mark> {
        None
    }

    /// New and Seen alerts about `query`, at most 8. Stub: none.
    pub(crate) fn alerts_for(&self, _query: Query<'_>) -> Vec<AlertBrief> {
        Vec::new()
    }

    /// True when Watch wants light samples on screens that do not sample.
    /// Stub: never.
    pub(crate) fn wants_live(&self, _prefs: &Prefs) -> bool {
        false
    }

    /// Gap between light samples: at least 5 s, else the power interval.
    pub(crate) fn interval(prefs: &Prefs) -> Duration {
        prefs.power.sample_interval().max(Duration::from_secs(5))
    }

    /// Feed one sample to the rules. Stub: nothing.
    pub(crate) fn on_sample(
        &mut self,
        _snapshot: &ProcessSnapshotSet,
        _flows: &crate::netview::FlowHistory,
        _now: SystemTime,
        _info: SampleInfo,
    ) {
    }

    /// Per-frame work: file batches, persistence checks, saving. Stub: nothing.
    pub(crate) fn tick(&mut self, _ctx: Option<&egui::Context>, _now: SystemTime, _gate: TickGate) {
    }

    /// Write pending state now. Stub: nothing.
    pub(crate) fn flush(&mut self) {}

    /// Open an alert in the detail.
    pub(crate) fn select(&mut self, id: AlertId) {
        self.selected = Some(id);
    }

    /// Test and shot hook: replace the engine's alerts with fixtures.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(&mut self, alerts: Vec<Alert>) {
        self.alerts = alerts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_is_inert_and_quiet() {
        let mut watch = Watch::inert();
        assert!(watch.mark_app("chrome.exe").is_none());
        assert!(watch.mark_dest("example.com").is_none());
        assert!(watch.mark_service("HTTPS").is_none());
        assert!(watch.alerts_for(Query::Service("HTTPS")).is_empty());
        assert!(!watch.wants_live(&Prefs::default()));
        watch.flush();
        assert_eq!(watch.view(), WatchView::Alerts);
    }

    #[test]
    fn the_light_interval_is_five_seconds_or_the_power_interval() {
        use crate::prefs::PowerMode;
        let at = |power| {
            Watch::interval(&Prefs {
                power,
                ..Prefs::default()
            })
        };
        assert_eq!(at(PowerMode::Low), Duration::from_secs(8));
        assert_eq!(at(PowerMode::Balanced), Duration::from_secs(5));
        assert_eq!(at(PowerMode::High), Duration::from_secs(5));
    }
}
