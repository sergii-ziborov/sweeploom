//! Watch: alerts for suspicious traffic, apps and file access.
//!
//! This is the contract module (spec W.6). The engine (W.2-W.5) lives in the
//! submodules: identity and places, the 26 rules, the alert book, open-file
//! batches, persistence checks and the store.

use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;

use crate::prefs::Prefs;

mod activity;
mod allow;
mod book;
mod catalog;
mod catalog_w2;
mod cmdline;
mod connlog;
mod decode;
mod engine;
mod files_job;
mod finding;
mod hooks;
mod lineage;
mod memory;
mod origin;
mod persist;
mod places;
mod procs;
mod queries;
mod queries_listen;
mod readers;
pub(crate) mod redact;
mod rewind_feed;
mod rules;
mod rules_app;
mod rules_file;
mod rules_net;
mod rules_rate;
mod sigs;
mod store;
mod types;
mod ui_act;
mod ui_alerts;
mod ui_alerts_at;
mod ui_detail;
mod ui_groups;
mod ui_list;
mod ui_origin;
mod ui_parts;
mod ui_report;
mod ui_rules;
mod ui_rules_agents;
mod ui_rules_table;
mod ui_rules_text;
mod ui_state;
mod ui_toast;
mod ui_toolbar;
mod w2_ui;
mod wifi;

#[cfg(debug_assertions)]
pub(crate) mod demo;
#[cfg(debug_assertions)]
pub(crate) mod demo_agents;
#[cfg(debug_assertions)]
pub(crate) mod demo_w2;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod rewind_ui_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod ui_tests;

// The contract re-exports; the Watch screen, the Inspector header and K use them.
#[allow(unused_imports)]
pub(crate) use catalog::{Needs, RULES, Rule, by_id};
pub(crate) use engine::Watch;
pub(crate) use hooks::{open_alert, open_rule, pick_tab, sidebar_badge, toast, top_tabs, ui};
// S places the Settings row.
#[allow(unused_imports)]
pub(crate) use hooks::settings_row;
#[allow(unused_imports)]
pub(crate) use types::{
    Actor, Alert, AlertId, AlertState, Evidence, Family, Mute, ProcessCard, Severity,
};
pub(crate) use ui_parts::alert_chip;

/// How many alerts a marker stands for. K draws the markers.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    /// Highest severity among them.
    pub severity: Severity,
    /// How many.
    pub count: usize,
}

/// One alert, as a list of markers shows it. K reads the title and the time.
#[allow(dead_code)]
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

/// What `alerts_for` is asked about. K asks by app, destination and service.
#[allow(dead_code)]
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

impl Watch {
    /// The tab the Watch screen shows.
    pub(crate) fn view(&self) -> WatchView {
        self.view
    }

    /// Switch tab.
    pub(crate) fn set_view(&mut self, view: WatchView) {
        self.view = view;
    }

    /// Show this rule's catalog text in the Rules detail.
    #[cfg(debug_assertions)]
    pub(crate) fn show_rule(&mut self, id: &'static str) {
        self.ui.rule = Some(id);
    }

    /// The alert open in the detail.
    pub(crate) fn selected(&self) -> Option<AlertId> {
        self.selected
    }

    /// Gap between light samples: at least 5 s, else the power interval.
    pub(crate) fn interval(prefs: &Prefs) -> Duration {
        prefs.power.sample_interval().max(Duration::from_secs(5))
    }

    /// Test and shot hook: replace the engine's alerts with fixtures.
    #[cfg(debug_assertions)]
    pub(crate) fn inject_fake(&mut self, alerts: Vec<Alert>) {
        self.book.alerts.clear();
        self.book.keys.clear();
        self.book.mutes.clear();
        self.fresh.clear();
        self.ui = ui_state::UiState::default();
        self.selected = None;
        self.fake = true;
        for alert in alerts {
            let key = places::actor_key(&alert.actor, self.places.windows);
            self.book.keys.insert(alert.id, key);
            self.book.alerts.push(alert);
        }
    }

    /// Shot hook: treat the New High alerts as if they had just fired, so the
    /// toast shows them.
    #[cfg(debug_assertions)]
    pub(crate) fn fake_fresh(&mut self) {
        self.fresh = (self.book.alerts.iter())
            .filter(|a| a.severity == Severity::High && a.state == AlertState::New)
            .map(|a| a.id)
            .collect();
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
