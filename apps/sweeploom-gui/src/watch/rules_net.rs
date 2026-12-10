//! Network rules that judge single connections and listeners (W.3).

use std::collections::HashMap;
use std::net::SocketAddr;

use sweeploom_core::{NetProto, NetState};
use sweeploom_network::NameSource;

use super::allow::{Identity, group};
use super::finding::{BLIND_BYTES, Finding, SECRET, cadence, escalate};
use super::procs::Proc;
use super::rules::{Ctx, public_remote};
use super::types::Severity;
use crate::netview::{FlowRecord, dest_group, service, service_port};

const LOLBIN_HIGH: &[&str] = &[
    "mshta",
    "regsvr32",
    "certutil",
    "bitsadmin",
    "wscript",
    "cscript",
    "installutil",
    "rundll32",
];
/// rundll32 forms Windows itself uses (WebDAV, Open With, printers, Control Panel).
pub(crate) const RUNDLL_BENIGN: &[&str] = &[
    "davclnt.dll,davsetcookie",
    "shell32.dll,openas_rundll",
    "printui.dll",
    "shell32.dll,control_rundll",
];
const RAW_OK_PORTS: &[u16] = &[80, 443, 53, 123, 853, 3478, 3479, 3480, 3481, 5223, 5228];
const ODD_PORTS: &[u16] = &[
    4444, 1337, 31337, 6667, 6668, 6669, 9001, 9030, 3333, 5555, 7777, 14444, 45700,
];
const ADMIN_PORTS: &[u16] = &[22, 3389, 5900, 5938];
const TUNNELS: &[&str] = &["ngrok", "cloudflared", "frpc", "chisel"];

/// The destination group of a connection; the address when it has no name.
pub(crate) fn dest_of(record: &FlowRecord, remote: SocketAddr) -> String {
    if record.host.is_empty() {
        remote.ip().to_string()
    } else {
        dest_group(&record.host)
    }
}

/// Fill in the network fields of a finding about `record`.
pub(crate) fn about_flow(finding: Finding, ctx: &Ctx, record: &FlowRecord, what: &str) -> Finding {
    let key = &record.key;
    let port = service_port(&key.local, key.remote.as_ref(), record.inbound);
    let (shown, dest) = match key.remote {
        Some(remote) => (remote.to_string(), Some(dest_of(record, remote))),
        None => (key.local.to_string(), None),
    };
    let named = if record.host.is_empty() || key.remote.is_none() {
        String::new()
    } else {
        format!(" ({})", record.host)
    };
    let text = format!("{what} {shown}{named}, {}", cadence(ctx.gap));
    let mut finding = finding.evidence(record.no.to_string(), text);
    finding.dest = dest;
    finding.service = Some(service(key.proto, port));
    if !ctx.info.bytes {
        finding = finding.blind(BLIND_BYTES);
    }
    finding
}

/// `net.lolbin`: a Windows tool attackers reuse has a public flow.
pub(crate) fn lolbin(ctx: &Ctx, out: &mut Vec<Finding>) {
    if !ctx.places.windows {
        return;
    }
    for (record, proc) in ctx.live() {
        let Some(remote) = public_remote(record) else {
            continue;
        };
        let high = LOLBIN_HIGH.contains(&proc.norm.as_str());
        let low = matches!(proc.norm.as_str(), "powershell" | "pwsh");
        // An elevated tool has no readable path: judged by name, never escalated.
        let genuine = proc.system
            || matches!(proc.ident, Identity::Unverified)
            || (proc.norm == "pwsh" && proc.ident.is_id("pwsh"));
        if !(high || low) || !genuine {
            continue;
        }
        if proc.norm == "rundll32" && RUNDLL_BENIGN.iter().any(|form| proc.cmd_l.contains(form)) {
            continue;
        }
        let base = if high { Severity::High } else { Severity::Low };
        let severity = escalate(base, proc, ctx.mem, ctx.now, SECRET);
        let group = dest_of(record, remote);
        let title = format!("{} connected to {group}", proc.name);
        let finding = Finding::of("net.lolbin", severity, proc, ctx.procs, group, title);
        out.push(about_flow(finding, ctx, record, "Connection to"));
    }
}

/// Skips shared by the quiet network rules.
fn quiet_skip(proc: &Proc, groups: u32) -> bool {
    proc.system || proc.dev || proc.is(groups) || !proc.judged()
}

/// `net.raw_ip`: a public address with no name, on an unusual port, for a while.
pub(crate) fn raw_ip(ctx: &Ctx, out: &mut Vec<Finding>) {
    let skip = group::BROWSER | group::P2P_CALLS_GAMES | group::VPN | group::SYNC_BACKUP;
    let mut repeats: HashMap<(u32, SocketAddr), usize> = HashMap::new();
    for (record, _) in ctx.owned() {
        if let Some(remote) = public_remote(record)
            && ctx.age(record.first_seen) <= 300.0
        {
            *repeats.entry((record.key.owner.pid, remote)).or_default() += 1;
        }
    }
    for (record, proc) in ctx.owned() {
        let Some(remote) = public_remote(record) else {
            continue;
        };
        if quiet_skip(proc, skip)
            || RAW_OK_PORTS.contains(&remote.port())
            || (8801..=8810).contains(&remote.port())
            || ctx.age(record.first_seen) < 60.0
            || (ctx.names)(&remote) != NameSource::Address
        {
            continue;
        }
        let lasted = record
            .last_seen
            .duration_since(record.first_seen)
            .is_ok_and(|gap| gap.as_secs() >= 30);
        let seen = repeats
            .get(&(record.key.owner.pid, remote))
            .copied()
            .unwrap_or(0);
        if !lasted && seen < 3 {
            continue;
        }
        let ip = remote.ip().to_string();
        let title = format!(
            "{} talked to unnamed address {ip} on port {}",
            proc.name,
            remote.port()
        );
        let finding = Finding::of("net.raw_ip", Severity::Low, proc, ctx.procs, ip, title);
        out.push(about_flow(finding, ctx, record, "Connection to"));
    }
}

/// `net.odd_port`: outbound to a port that attack tools default to.
pub(crate) fn odd_port(ctx: &Ctx, out: &mut Vec<Finding>) {
    for (record, proc) in ctx.live() {
        let Some(remote) = public_remote(record) else {
            continue;
        };
        let port = remote.port();
        // `adb` on 5555 is the Android debug bridge, but only the real one.
        if !ODD_PORTS.contains(&port) || (port == 5555 && proc.ident.is_id("adb")) {
            continue;
        }
        let tor_browser = proc.norm == "tor" && in_tor_browser(proc, ctx);
        let severity = if tor_browser {
            Severity::Low
        } else {
            Severity::Medium
        };
        let title = if tor_browser {
            "Tor in use".to_owned()
        } else {
            format!("{} connected to port {port}", proc.name)
        };
        let target = format!("{}:{port}", remote.ip());
        let finding = Finding::of("net.odd_port", severity, proc, ctx.procs, target, title);
        out.push(about_flow(finding, ctx, record, "Connection to"));
    }
}

fn in_tor_browser(proc: &Proc, ctx: &Ctx) -> bool {
    proc.exe_c.as_deref().is_some_and(|exe| {
        exe.split(ctx.places.sep())
            .any(|part| part == "tor browser")
    })
}

/// A dev server: a verified interpreter listening on a dev port.
fn dev_server(proc: &Proc, port: u16) -> bool {
    let dev_port = matches!(port, 3000..=3999 | 4200 | 5000..=5999 | 8000..=8999 | 9000..=9999);
    dev_port && proc.is(group::INTERPRETER)
}

/// The OS service that owns an admin port.
fn system_service(proc: &Proc, ctx: &Ctx) -> bool {
    let openssh = ctx.places.system_root.as_ref().is_some_and(|root| {
        let dir = ctx.places.join(root, "system32/openssh");
        proc.exe_c
            .as_deref()
            .is_some_and(|exe| super::places::under(exe, &dir, ctx.places.sep()))
    });
    (proc.norm == "sshd" && (openssh || proc.ident.is_id("openssh-server")))
        || (proc.system && matches!(proc.norm.as_str(), "svchost" | "screensharingd"))
}

/// `net.listen_any`: a new program listening for the network, or an admin port.
pub(crate) fn listen_any(ctx: &Ctx, out: &mut Vec<Finding>) {
    for (record, proc) in ctx.live() {
        let local = record.key.local;
        if record.key.proto != NetProto::Tcp
            || record.state != NetState::Listen
            || !proc.judged()
            || local.ip().is_loopback()
        {
            continue;
        }
        let port = local.port();
        let any = local.ip().is_unspecified();
        let new_any = any && (proc.odd || proc.fresh);
        let admin = ADMIN_PORTS.contains(&port) && !system_service(proc, ctx);
        if !(new_any || admin) || proc.is(group::DOCKER_WSL) || dev_server(proc, port) {
            continue;
        }
        let severity = if proc.is(group::REMOTE_ACCESS) {
            Severity::Low
        } else {
            Severity::Medium
        };
        let title = format!("{} listens on port {port} for other machines", proc.name);
        let target = format!("tcp/{port}");
        let finding = Finding::of("net.listen_any", severity, proc, ctx.procs, target, title);
        out.push(about_flow(finding, ctx, record, "Listening on"));
    }
}

/// `net.tunnel`: a tunnel tool, `ssh -R`/`-D`, `plink -R`, or a bare tor.
pub(crate) fn tunnel(ctx: &Ctx, out: &mut Vec<Finding>) {
    for proc in &ctx.procs.list {
        let forward = |letters: &[char]| {
            proc.command.split_whitespace().skip(1).any(|token| {
                token.len() >= 2
                    && token.starts_with('-')
                    && !token.starts_with("--")
                    && token[1..].chars().all(|c| c.is_ascii_alphabetic())
                    && token[1..].chars().any(|c| letters.contains(&c))
            })
        };
        let tool = TUNNELS.contains(&proc.norm.as_str())
            || (proc.norm == "ssh" && forward(&['R', 'D']))
            || (proc.norm == "plink" && forward(&['R']));
        let bare_tor = proc.norm == "tor" && !in_tor_browser(proc, ctx);
        if !(tool || bare_tor) {
            continue;
        }
        let verified = matches!(proc.ident, Identity::Verified(_));
        let severity = if bare_tor || proc.odd || !verified {
            Severity::Medium
        } else {
            Severity::Low
        };
        let title = format!("{} is running a tunnel", proc.name);
        let text = format!(
            "Process {} running: {}",
            proc.key.pid,
            super::redact::command(&proc.command)
        );
        let finding = Finding::of(
            "net.tunnel",
            severity,
            proc,
            ctx.procs,
            proc.norm.clone(),
            title,
        );
        out.push(finding.evidence(proc.instance(), text));
    }
}
