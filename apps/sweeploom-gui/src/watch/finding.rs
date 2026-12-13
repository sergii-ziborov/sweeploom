//! What one rule saw in one sample or batch, before it is folded into an alert.

use std::net::IpAddr;
use std::path::PathBuf;
use std::time::SystemTime;

use sweeploom_core::ProcessKey;

use super::allow::Identity;
use super::memory::Memory;
use super::procs::{Proc, Procs};
use super::types::{Actor, Origin, ProcessCard, Severity};

/// What Watch could not see. Stored by text, mapped back on load.
pub(crate) const BLIND: &[&str] = &[
    BLIND_EXE,
    BLIND_COMMAND,
    BLIND_BYTES,
    BLIND_CONTENTS,
    BLIND_ACTOR,
    BLIND_REASON,
    BLIND_NAMES,
    BLIND_RENAMES,
];
/// The exe path was unreadable.
pub(crate) const BLIND_EXE: &str = "The exe is unreadable (the process runs as administrator)";
/// No command line.
pub(crate) const BLIND_COMMAND: &str = "No command line";
/// No byte counts.
pub(crate) const BLIND_BYTES: &str = "No byte counts without admin rights";
/// File rules never read contents.
pub(crate) const BLIND_CONTENTS: &str = "File contents are never read; only that the file was open";
/// Wi-Fi: no 802.11 reason and no sender on this OS.
pub(crate) const BLIND_REASON: &str =
    "This OS does not report the 802.11 reason or who ended the connection";
/// Wi-Fi: the OS hides network names.
pub(crate) const BLIND_NAMES: &str = "Network names are hidden: location access is off";
/// Activity: renames leave no trace.
pub(crate) const BLIND_RENAMES: &str = "Renames are not observed; only files held open";
/// Startup and settings changes have no known author.
pub(crate) const BLIND_ACTOR: &str = "Which program made the change is not known";

/// Escalator bits.
pub(crate) const ODD: u8 = 1;
/// The `fresh` escalator.
pub(crate) const FRESH: u8 = 2;
/// The `touched_secret` escalator.
pub(crate) const SECRET: u8 = 4;

/// One observation by one rule.
#[derive(Clone, Debug)]
pub(crate) struct Finding {
    /// Rule id; mapped to the catalog when folded.
    pub rule: &'static str,
    /// Severity after escalation.
    pub severity: Severity,
    /// Who.
    pub actor: Actor,
    /// Dedupe key of the actor.
    pub actor_key: String,
    /// What the rule keys on.
    pub target: String,
    /// Says only what was observed.
    pub title: String,
    /// Evidence dedupe key.
    pub key: String,
    /// Evidence text.
    pub text: String,
    /// The process now.
    pub card: Option<ProcessCard>,
    /// The live process, if any.
    pub proc: Option<ProcessKey>,
    /// What Watch could not see.
    pub blind: Vec<&'static str>,
    /// Destination group.
    pub dest: Option<String>,
    /// Service label.
    pub service: Option<String>,
    /// File target.
    pub path: Option<PathBuf>,
    /// The agent session or tool behind it.
    pub origin: Option<Origin>,
    /// A signed known app's update or poll rhythm.
    pub poll: bool,
}

impl Finding {
    /// A finding about a live process.
    pub(crate) fn of(
        rule: &'static str,
        severity: Severity,
        proc: &Proc,
        procs: &Procs,
        target: impl Into<String>,
        title: String,
    ) -> Self {
        let mut blind = Vec::new();
        if proc.exe_c.is_none() {
            blind.push(BLIND_EXE);
        }
        if proc.command.trim().is_empty() {
            blind.push(BLIND_COMMAND);
        }
        Self {
            rule,
            severity,
            actor: proc.actor(),
            actor_key: proc.actor_key.clone(),
            target: target.into(),
            title,
            key: proc.instance(),
            text: String::new(),
            card: Some(procs.card(proc)),
            proc: Some(proc.key),
            blind,
            dest: None,
            service: None,
            path: None,
            origin: None,
            poll: false,
        }
    }

    /// A finding with no known actor (startup entries, hosts, proxy).
    pub(crate) fn unknown(
        rule: &'static str,
        severity: Severity,
        target: String,
        title: String,
    ) -> Self {
        Self {
            rule,
            severity,
            actor: Actor {
                name: "unknown".to_owned(),
                exe: None,
            },
            // One key per change, so a mute covers that change and nothing else.
            actor_key: format!("unknown|{target}"),
            target,
            title,
            key: String::new(),
            text: String::new(),
            card: None,
            proc: None,
            blind: vec![BLIND_ACTOR],
            dest: None,
            service: None,
            path: None,
            origin: None,
            poll: false,
        }
    }

    /// Set the evidence key and text.
    pub(crate) fn evidence(mut self, key: impl Into<String>, text: String) -> Self {
        self.key = key.into();
        self.text = text;
        self
    }

    /// Add a "could not see" line.
    pub(crate) fn blind(mut self, line: &'static str) -> Self {
        if !self.blind.contains(&line) {
            self.blind.push(line);
        }
        self
    }
}

/// Raise `base` one step per escalator in `which` that holds. Unverified
/// actors are never escalated.
pub(crate) fn escalate(
    base: Severity,
    proc: &Proc,
    mem: &Memory,
    now: SystemTime,
    which: u8,
) -> Severity {
    if matches!(proc.ident, Identity::Unverified) {
        return base;
    }
    let mut severity = base;
    if which & ODD != 0 && proc.odd {
        severity = severity.raised();
    }
    if which & FRESH != 0 && proc.fresh {
        severity = severity.raised();
    }
    if which & SECRET != 0 && mem.touched_secret(&proc.actor_key, now) {
        severity = severity.raised();
    }
    severity
}

/// Not loopback, link-local, RFC 1918, ULA, CGNAT, multicast or unspecified.
pub(crate) fn public(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    };
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || (a == 100 && (64..128).contains(&b))
                || a == 0)
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80)
        }
    }
}

/// RFC 1918, ULA or link-local: a machine on the local network.
pub(crate) fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// "seen in samples 5 s apart".
pub(crate) fn cadence(gap: f32) -> String {
    format!("seen in samples {:.0} s apart", gap.max(1.0))
}
