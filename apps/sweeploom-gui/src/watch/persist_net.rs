//! The hosts-file and proxy checks of the persistence monitor.

use super::super::finding::Finding;
use super::super::redact;
use super::super::types::Severity;
use super::{Baselines, Hosts};

/// Names Docker Desktop keeps pointing at the host's current address. The
/// address changes with the network, so a changed line for them is not news.
const DOCKER_NAMES: &[&str] = &[
    "host.docker.internal",
    "gateway.docker.internal",
    "kubernetes.docker.internal",
];
/// Proxy values remembered, newest last.
const SEEN_MAX: usize = 16;

/// A hosts line that maps only Docker Desktop's own names.
fn docker_line(line: &str) -> bool {
    let line = line.split('#').next().unwrap_or("");
    let names: Vec<&str> = line.split_whitespace().skip(1).collect();
    !names.is_empty() && names.iter().all(|name| DOCKER_NAMES.contains(name))
}

/// A hosts file that gained or changed a line is Medium. Removed lines, and
/// Docker Desktop's address refresh, are not.
pub(super) fn diff_hosts(base: &mut Baselines, now: Hosts, out: &mut Vec<Finding>) {
    let stamp = (now.size, now.mtime_ms);
    if base.hosts.is_some() {
        let added: Vec<&str> = now
            .lines
            .iter()
            .filter(|line| !base.hosts_lines.contains(line) && !docker_line(line))
            .map(String::as_str)
            .take(10)
            .collect();
        if !added.is_empty() {
            let text = format!("Added: {}", added.join("; "));
            let title = "The hosts file changed".to_owned();
            let finding =
                Finding::unknown("file.hosts", Severity::Medium, "hosts".to_owned(), title)
                    .evidence(format!("{}:{}", now.size, now.mtime_ms), text);
            out.push(finding);
        }
    }
    base.hosts = Some(stamp);
    base.hosts_lines = now.lines;
}

fn remember(seen: &mut Vec<String>, value: &str) {
    if !value.is_empty() && !seen.iter().any(|known| known == value) {
        seen.push(value.to_owned());
        if seen.len() > SEEN_MAX {
            seen.remove(0);
        }
    }
}

/// A proxy server that was never on while Watch looked, or a PAC address it
/// never saw. A corporate PAC that a VPN clears and sets again is not new.
/// Values are stored with query strings and credentials removed.
pub(super) fn diff_proxy(base: &mut Baselines, now: (String, String, u32), out: &mut Vec<Finding>) {
    let (server, pac, enable) = (redact::url(&now.0), redact::url(&now.1), now.2);
    if let (true, Some((old_server, old_pac, old_on))) = (base.proxy_seen.is_empty(), &base.proxy) {
        // A baseline stored before `proxy_seen` existed: its values were seen.
        let (old_server, old_pac) = (redact::url(old_server), redact::url(old_pac));
        let mut seen = Vec::new();
        if *old_on != 0 {
            remember(&mut seen, &old_server);
        }
        remember(&mut seen, &old_pac);
        base.proxy_seen = seen;
    }
    if base.proxy.is_some() {
        let new_server = enable != 0 && !server.is_empty() && !base.proxy_seen.contains(&server);
        let new_pac = !pac.is_empty() && !base.proxy_seen.contains(&pac);
        if new_server || new_pac {
            let value = if pac.is_empty() { &server } else { &pac };
            let title = format!("Proxy settings changed to {value}");
            let text = format!("Proxy server '{server}', PAC '{pac}', enabled {enable}");
            let finding =
                Finding::unknown("net.proxy", Severity::Medium, "proxy".to_owned(), title)
                    .evidence(format!("{server}|{pac}|{enable}"), text);
            out.push(finding);
        }
    }
    if enable != 0 {
        remember(&mut base.proxy_seen, &server);
    }
    remember(&mut base.proxy_seen, &pac);
    base.proxy = Some((server, pac, enable));
}
