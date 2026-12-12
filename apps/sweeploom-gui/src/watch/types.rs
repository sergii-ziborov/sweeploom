//! Watch data types (spec W.5 and W.6). Complete in P0 so fixtures compile.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sweeploom_core::{ProcessKey, ProcessSafetyClass};

use super::catalog::Rule;
pub(crate) use super::origin::Origin;
use crate::theme::Tone;

/// How worrying an alert is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) enum Severity {
    /// Expected activity of a trusted agent session or a known app, kept for the record.
    Info,
    /// Worth a look.
    Low,
    /// Unusual.
    Medium,
    /// Matches a known attack pattern.
    High,
}

impl Severity {
    /// Pill and dot color.
    pub(crate) fn tone(self) -> Tone {
        match self {
            Self::High => Tone::Warn,
            Self::Medium => Tone::Caution,
            Self::Low => Tone::Info,
            Self::Info => Tone::Muted,
        }
    }

    /// One more step, capped at High. Escalators use it.
    pub(crate) fn raised(self) -> Self {
        match self {
            Self::Info => Self::Low,
            Self::Low => Self::Medium,
            Self::Medium | Self::High => Self::High,
        }
    }
}

/// What kind of observation a rule makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Family {
    /// Connections and listeners.
    Network,
    /// Running processes.
    Apps,
    /// Open files and startup entries.
    Files,
}

impl Family {
    /// Label for filters and tables.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Network => "Network",
            Self::Apps => "Apps",
            Self::Files => "Files",
        }
    }
}

/// Stable id of one alert: FNV-1a of (rule id, actor key, target).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) struct AlertId(pub u64);

impl AlertId {
    /// Hash the dedupe key. The same key gives the same id on every run.
    pub(crate) fn new(rule: &str, actor_key: &str, target: &str) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for part in [rule, actor_key, target] {
            for byte in part.bytes().chain(std::iter::once(0xff)) {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
        Self(hash)
    }
}

/// Who an alert is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Actor {
    /// Image name.
    pub name: String,
    /// Executable path, when readable.
    pub exe: Option<PathBuf>,
}

/// The process as it was when the alert was created or gained evidence.
#[derive(Clone, Debug)]
pub(crate) struct ProcessCard {
    /// Image name.
    pub name: String,
    /// OS pid.
    pub pid: u32,
    /// Executable path.
    pub exe: Option<PathBuf>,
    /// Command line, redacted, at most 1 KiB.
    pub command: String,
    /// Parent: name, exe, redacted command.
    pub parent: Option<(String, Option<PathBuf>, String)>,
    /// Parent of the parent.
    pub grandparent: Option<String>,
    /// Start time.
    pub started: Option<SystemTime>,
    /// How the app classifies the process.
    pub class: ProcessSafetyClass,
    /// "verified: chrome", "plain" or "unverified".
    pub identity: &'static str,
    /// A PowerShell `-EncodedCommand` decoded to text (never run), redacted.
    pub decoded: Option<String>,
}

/// Where an alert is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlertState {
    /// Not opened yet; counts in the badge.
    New,
    /// Opened or marked seen.
    Seen,
    /// Hidden from the default list.
    Dismissed {
        /// Severity when it was dismissed.
        severity: Severity,
        /// When.
        at: SystemTime,
    },
}

impl AlertState {
    /// True once the user dismissed it.
    pub(crate) fn is_dismissed(&self) -> bool {
        matches!(self, Self::Dismissed { .. })
    }
}

/// One observed fact behind an alert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Evidence {
    /// When it was observed.
    pub at: SystemTime,
    /// Dedupe key: a flow number, a path or `pid@start`.
    pub key: String,
    /// What was observed, with the sample cadence.
    pub text: String,
}

/// One alert, folded by `(rule, actor_key, target)`.
#[derive(Clone, Debug)]
pub(crate) struct Alert {
    /// Stable id.
    pub id: AlertId,
    /// The rule that fired.
    pub rule: &'static Rule,
    /// Current severity: the highest seen.
    pub severity: Severity,
    /// Who.
    pub actor: Actor,
    /// What the rule keys on: dest group, parent name, class, entry or pattern.
    pub target: String,
    /// Says only what was observed.
    pub title: String,
    /// First observation.
    pub first_seen: SystemTime,
    /// Latest observation.
    pub last_seen: SystemTime,
    /// Distinct pieces of evidence seen.
    pub count: u32,
    /// Newest first, at most 20.
    pub evidence: VecDeque<Evidence>,
    /// First capture.
    pub card: Option<ProcessCard>,
    /// Latest capture; replaces `card` in the UI when newer.
    pub last_card: Option<ProcessCard>,
    /// What Watch could not see for this alert.
    pub blind: Vec<&'static str>,
    /// Live members, at most 8. Not persisted.
    pub procs: Vec<ProcessKey>,
    /// Destination group, for network rules.
    pub dest: Option<String>,
    /// Service label, for network rules.
    pub service: Option<String>,
    /// File target, for file rules.
    pub path: Option<PathBuf>,
    /// Lifecycle state.
    pub state: AlertState,
    /// Fired again after the user dismissed it.
    pub refired: bool,
    /// The agent session or tool that started the process, when one did.
    pub origin: Option<Origin>,
    /// A signed known app's update or poll rhythm (`net.beacon`).
    pub poll: bool,
}

/// A mute. The string is the actor key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mute {
    /// Every rule, for one app.
    App(String),
    /// One rule, for one app.
    RuleApp(&'static Rule, String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_orders_and_raises_to_high() {
        assert!(Severity::Low < Severity::Medium && Severity::Medium < Severity::High);
        assert_eq!(Severity::Low.raised(), Severity::Medium);
        assert_eq!(Severity::High.raised(), Severity::High);
        assert_eq!(Severity::High.tone(), Tone::Warn);
        assert_eq!(Severity::Medium.tone(), Tone::Caution);
        assert_eq!(Severity::Low.tone(), Tone::Info);
    }

    #[test]
    fn alert_ids_are_stable_and_depend_on_every_part() {
        let id = AlertId::new("net.beacon", "c:\\x\\app-*\\x.exe", "203.0.113.7");
        assert_eq!(
            id,
            AlertId::new("net.beacon", "c:\\x\\app-*\\x.exe", "203.0.113.7")
        );
        assert_ne!(
            id,
            AlertId::new("net.fanout", "c:\\x\\app-*\\x.exe", "203.0.113.7")
        );
        assert_ne!(
            id,
            AlertId::new("net.beacon", "c:\\y\\x.exe", "203.0.113.7")
        );
        assert_ne!(
            id,
            AlertId::new("net.beacon", "c:\\x\\app-*\\x.exe", "198.51.100.1")
        );
        // The parts cannot be shifted into each other.
        assert_ne!(AlertId::new("ab", "c", ""), AlertId::new("a", "bc", ""));
    }

    #[test]
    fn family_labels() {
        assert_eq!(Family::Network.label(), "Network");
        assert_eq!(Family::Files.label(), "Files");
    }
}
