//! State the Watch screen keeps between frames: filters, open panes, toasts.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sweeploom_core::{ProcessKey, SessionId};

use super::Alert;
use super::types::{AlertId, Family, Severity};

/// How long the Undo toast stays after a dismissal.
pub(super) const UNDO_FOR: Duration = Duration::from_secs(5);

/// What the user asked for on the Alerts tab; the screen applies it after drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// Open the process in the Inspector.
    Inspect(ProcessKey),
    /// Network › Flows with this filter.
    ///
    /// The flag turns on Show listeners: the alert is about a listening socket.
    Connections(String, bool),
    /// Show this file in the file manager.
    Reveal(PathBuf),
    /// Copy this text.
    Copy(String),
    /// Hide the alert (an Undo toast follows).
    Dismiss(AlertId),
    /// Bring a dismissed alert back.
    Restore(AlertId),
    /// Mute its app: for this rule only (`false`) or for every rule.
    Mute(AlertId, bool),
    /// Select an alert in the list.
    Select(AlertId),
    /// Narrow pages: back from the detail to the list.
    Back,
    /// Go to the Rules tab.
    Rules,
    /// Open an agent session in the Inspector.
    Session(SessionId),
    /// Open or close a group of the list, by its key.
    Toggle(String),
}

/// Which severities the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum SevFilter {
    /// Every severity.
    #[default]
    All,
    /// Only this severity.
    Only(Severity),
}

impl SevFilter {
    /// The alert passes.
    pub(super) fn allows(self, alert: &Alert) -> bool {
        match self {
            Self::All => true,
            Self::Only(severity) => alert.severity == severity,
        }
    }
}

/// Which pane of the Rules tab is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum RulesPane {
    /// The catalog table.
    #[default]
    Rules,
    /// Mutes.
    Mutes,
}

/// Everything the screen remembers.
#[derive(Debug, Default)]
pub(crate) struct UiState {
    /// Severity filter.
    pub sev: SevFilter,
    /// Family filter.
    pub family: Option<Family>,
    /// Show dismissed alerts.
    pub dismissed: bool,
    /// Search text.
    pub search: String,
    /// Below 900 px the detail replaces the list while this is set.
    pub detail: bool,
    /// The selected row is scrolled into view once.
    pub reveal: bool,
    /// Groups of the list the user opened (agent sessions, known-app polls).
    pub open_groups: HashSet<String>,
    /// The catalog row open in the Rules detail.
    pub rule: Option<&'static str>,
    /// Narrow Rules: the detail replaces the table while this is set.
    pub rule_detail: bool,
    /// Rules or Mutes.
    pub pane: RulesPane,
    /// "Clear alert history" waits for a second click.
    pub confirm_clear: bool,
    /// The "What Watch can see" window is open.
    pub can_see: bool,
    /// New High alerts not yet shown or dismissed as a toast.
    pub toasts: Vec<AlertId>,
    /// The Undo toast is shown until this time.
    pub undo_until: Option<Instant>,
}

impl UiState {
    /// True while the Undo toast should show.
    pub(super) fn undo_live(&self, now: Instant) -> bool {
        self.undo_until.is_some_and(|until| now < until)
    }
}
