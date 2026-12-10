//! Persistence checks (W.3): startup entries, the hosts file and proxy
//! settings, diffed against a stored baseline. The first run only records it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::finding::Finding;
use super::places::{Places, canon_str};
use super::types::Severity;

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
    /// `(name, mtime_ms, size)`.
    pub startup: Option<Vec<(String, u64, u64)>>,
    /// `(name, value)`.
    pub run: Option<Vec<(String, String)>>,
    /// `(size, mtime_ms)`.
    pub hosts: Option<(u64, u64)>,
    /// Non-comment hosts lines.
    pub hosts_lines: Vec<String>,
    /// `(server, pac, enable)`.
    pub proxy: Option<(String, String, u32)>,
}

/// The startup script SweepLoom itself installs.
const OWN_ENTRY: &str = "sweeploom.cmd";

fn startup_finding(
    name: &str,
    target: Option<&str>,
    path: Option<PathBuf>,
    places: &Places,
) -> Finding {
    let installed = target.is_some_and(|target| {
        let canon = canon_str(target.trim_matches('"'), places.windows);
        places.install_root(&canon)
    });
    let severity = if installed {
        Severity::Low
    } else {
        Severity::Medium
    };
    let to = target.map_or_else(String::new, |target| format!(" to start {target}"));
    let title = format!("New startup entry {name}{to}");
    let text = format!("Startup entry {name}{to}");
    let mut finding = Finding::unknown("file.autostart", severity, name.to_owned(), title)
        .evidence(format!("{name}|{}", target.unwrap_or("")), text);
    finding.path = path;
    finding
}

fn diff_startup(
    base: &mut Baselines,
    now: Vec<StartupEntry>,
    places: &Places,
    out: &mut Vec<Finding>,
) {
    let rows: Vec<(String, u64, u64)> = now
        .iter()
        .map(|e| (e.name.clone(), e.mtime_ms, e.size))
        .collect();
    if let Some(old) = &base.startup {
        for entry in now.iter().filter(|e| e.name.to_lowercase() != OWN_ENTRY) {
            if !old.contains(&(entry.name.clone(), entry.mtime_ms, entry.size)) {
                let finding = startup_finding(
                    &entry.name,
                    entry.target.as_deref(),
                    Some(entry.path.clone()),
                    places,
                );
                out.push(finding);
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
    if let Some(old) = &base.run {
        for (name, value) in now.iter().filter(|row| !old.contains(row)) {
            if name.to_lowercase().ends_with("\\sweeploom") {
                continue;
            }
            out.push(startup_finding(
                name,
                Some(first_command(value)),
                None,
                places,
            ));
        }
    }
    base.run = Some(now);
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

fn diff_hosts(base: &mut Baselines, now: Hosts, out: &mut Vec<Finding>) {
    let stamp = (now.size, now.mtime_ms);
    if base.hosts.is_some_and(|old| old != stamp) {
        let added: Vec<&String> = now
            .lines
            .iter()
            .filter(|line| !base.hosts_lines.contains(line))
            .collect();
        let shown: Vec<&str> = added.iter().take(10).map(|line| line.as_str()).collect();
        let text = if shown.is_empty() {
            "The hosts file changed; no lines were added".to_owned()
        } else {
            format!("Added: {}", shown.join("; "))
        };
        let title = "The hosts file changed".to_owned();
        let finding = Finding::unknown("file.hosts", Severity::Medium, "hosts".to_owned(), title)
            .evidence(format!("{}:{}", now.size, now.mtime_ms), text);
        out.push(finding);
    }
    base.hosts = Some(stamp);
    base.hosts_lines = now.lines;
}

fn diff_proxy(base: &mut Baselines, now: (String, String, u32), out: &mut Vec<Finding>) {
    if let Some((server, pac, enable)) = &base.proxy {
        let turned_on = *enable == 0 && now.2 != 0;
        let server_set = !now.0.is_empty() && now.0 != *server;
        let pac_set = !now.1.is_empty() && now.1 != *pac;
        if turned_on || server_set || pac_set {
            let value = if now.1.is_empty() {
                now.0.clone()
            } else {
                now.1.clone()
            };
            let title = format!("Proxy settings changed to {value}");
            let text = format!(
                "Proxy server '{}', PAC '{}', enabled {}",
                now.0, now.1, now.2
            );
            let finding =
                Finding::unknown("net.proxy", Severity::Medium, "proxy".to_owned(), title)
                    .evidence(format!("{}|{}|{}", now.0, now.1, now.2), text);
            out.push(finding);
        }
    }
    base.proxy = Some(now);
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
        diff_hosts(base, hosts, &mut out);
    }
    if let Some(proxy) = reading.proxy {
        diff_proxy(base, proxy, &mut out);
    }
    out
}

#[cfg(test)]
#[path = "persist_tests.rs"]
mod tests;
