//! Persistence checks (W.3): startup entries, the hosts file and proxy
//! settings, diffed against a stored baseline. The first run only records it.
//!
//! The baseline holds no secrets: Run values and proxy settings are stored
//! redacted, with versions normalised (spec W.5, point 7).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::finding::Finding;
use super::places::Places;
use super::redact;

#[path = "persist_grade.rs"]
mod grade;
#[path = "persist_net.rs"]
mod net;
#[path = "persist_read.rs"]
pub(crate) mod read;

/// One startup entry as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StartupEntry {
    /// File name or plist/desktop name.
    pub name: String,
    /// Modified, unix ms.
    pub mtime_ms: u64,
    /// Size in bytes.
    pub size: u64,
    /// What it starts, when it could be read.
    pub target: Option<String>,
    /// The entry file.
    pub path: PathBuf,
}

/// The hosts file as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Hosts {
    /// Size in bytes.
    pub size: u64,
    /// Modified, unix ms.
    pub mtime_ms: u64,
    /// Non-comment lines, from the first 64 KB.
    pub lines: Vec<String>,
}

/// One check. `None` parts could not be read and keep their baseline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reading {
    /// Startup folder, LaunchAgents, autostart and systemd user units.
    pub startup: Option<Vec<StartupEntry>>,
    /// HKCU Run and RunOnce values, as `(key\name, value)`.
    pub run: Option<Vec<(String, String)>>,
    /// The hosts file.
    pub hosts: Option<Hosts>,
    /// Proxy server, PAC URL and ProxyEnable.
    pub proxy: Option<(String, String, u32)>,
}

/// What the last check saw. Stored in `watch.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Baselines {
    /// `(name, mtime_ms, size)`, name with versions normalised.
    pub startup: Option<Vec<(String, u64, u64)>>,
    /// `(name, value)`, both normalised and the value redacted.
    pub run: Option<Vec<(String, String)>>,
    /// `(size, mtime_ms)`.
    pub hosts: Option<(u64, u64)>,
    /// Non-comment hosts lines.
    pub hosts_lines: Vec<String>,
    /// `(server, pac, enable)`, redacted.
    pub proxy: Option<(String, String, u32)>,
    /// Proxy servers seen switched on and PAC addresses seen, redacted.
    pub proxy_seen: Vec<String>,
}

/// The startup script SweepLoom itself installs.
const OWN_ENTRY: &str = "sweeploom.cmd";

/// A new startup entry. `command` is the whole Run value, a script's first
/// command or a shortcut's target.
fn startup_finding(
    name: &str,
    command: Option<&str>,
    path: Option<PathBuf>,
    places: &Places,
) -> Finding {
    let severity = grade::severity(command, places);
    let program = command.map(first_command);
    let to = program.map_or_else(String::new, |program| format!(" to start {program}"));
    let title = format!("New startup entry {name}{to}");
    let text = match command {
        Some(command) => format!("Startup entry {name}: {}", redact::command(command)),
        None => format!("Startup entry {name}"),
    };
    let target = grade::normalize(name);
    let key = format!("{target}|{}", grade::normalize(program.unwrap_or("")));
    let mut finding =
        Finding::unknown("file.autostart", severity, target, title).evidence(key, text);
    finding.path = path;
    finding
}

fn diff_startup(
    base: &mut Baselines,
    now: Vec<StartupEntry>,
    places: &Places,
    out: &mut Vec<Finding>,
) {
    let row = |e: &StartupEntry| (grade::normalize(&e.name), e.mtime_ms, e.size);
    let rows: Vec<(String, u64, u64)> = now.iter().map(row).collect();
    if let Some(old) = &base.startup {
        for entry in now.iter().filter(|e| e.name.to_lowercase() != OWN_ENTRY) {
            if !old.contains(&row(entry)) {
                out.push(startup_finding(
                    &entry.name,
                    entry.target.as_deref(),
                    Some(entry.path.clone()),
                    places,
                ));
            }
        }
    }
    base.startup = Some(rows);
}

fn diff_run(
    base: &mut Baselines,
    now: Vec<(String, String)>,
    places: &Places,
    out: &mut Vec<Finding>,
) {
    let row = |(name, value): &(String, String)| {
        (
            grade::normalize(name),
            grade::normalize(&redact::command(value)),
        )
    };
    let rows: Vec<(String, String)> = now.iter().map(row).collect();
    if let Some(old) = &base.run {
        for (entry, key) in now.iter().zip(&rows).filter(|(_, key)| !old.contains(key)) {
            let name = &entry.0;
            if name.to_lowercase().ends_with("\\sweeploom") || key.0.is_empty() {
                continue;
            }
            out.push(startup_finding(name, Some(&entry.1), None, places));
        }
    }
    base.run = Some(rows);
}

/// The program part of a command: a quoted path, or up to `.exe`, or the first word.
pub(crate) fn first_command(value: &str) -> &str {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest);
    }
    let lower = value.to_ascii_lowercase();
    match lower.find(".exe") {
        Some(at) => &value[..at + 4],
        None => value.split_whitespace().next().unwrap_or(value),
    }
}

/// Diff one reading against the baseline and move the baseline forward.
pub(crate) fn diff(base: &mut Baselines, reading: Reading, places: &Places) -> Vec<Finding> {
    let mut out = Vec::new();
    if let Some(startup) = reading.startup {
        diff_startup(base, startup, places, &mut out);
    }
    if let Some(run) = reading.run {
        diff_run(base, run, places, &mut out);
    }
    if let Some(hosts) = reading.hosts {
        net::diff_hosts(base, hosts, &mut out);
    }
    if let Some(proxy) = reading.proxy {
        net::diff_proxy(base, proxy, &mut out);
    }
    out
}

#[cfg(test)]
#[path = "persist_tests.rs"]
mod tests;
