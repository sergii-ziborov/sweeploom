//! Network rules over many connections: beacons, fan-out and uploads (W.3).

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::time::Duration;

use super::allow::group;
use super::connlog::{RETAIN, Stamp, period};
use super::finding::{FRESH, Finding, ODD, SECRET, cadence, escalate, private, public};
use super::memory::ms;
use super::procs::Proc;
use super::rules::{Ctx, public_remote};
use super::rules_net::dest_of;
use super::sigs::Sig;
use super::types::Severity;

/// Ports of remote administration and file sharing.
const LATERAL_PORTS: &[u16] = &[22, 23, 445, 3389, 5900, 5985, 5986];
/// The fan-out and upload window.
const WINDOW: Duration = Duration::from_secs(300);

/// `net.beacon`: at least six new short connections to one place, on a rhythm.
pub(crate) fn beacon(ctx: &Ctx, out: &mut Vec<Finding>) {
    let skip = group::BROWSER | group::UPDATER | group::SYNC_BACKUP | group::P2P_CALLS_GAMES;
    for key in ctx.changed {
        let Some(proc) = ctx.procs.by_actor(&key.actor) else {
            continue;
        };
        // A signed known app checking for updates or syncing: Low, grouped.
        let sig = (proc.is(group::POLLER).then_some(proc.exe_c.as_deref()))
            .flatten()
            .map(|exe| ctx.mem.sigs.get(exe, ms(ctx.now)));
        if sig == Some(Sig::Pending) {
            continue;
        }
        let poll = sig.as_ref().is_some_and(Sig::ok);
        // A poller whose signature fails is a tampered or replaced copy: the
        // groups that excuse the real app do not excuse it.
        let counterfeit = sig == Some(Sig::Invalid);
        let excused = proc.is(skip) && !counterfeit;
        if !poll && (proc.system || proc.dev || excused || !proc.judged()) {
            continue;
        }
        let Some(stamps) = ctx.log.stamps(key) else {
            continue;
        };
        let recent: Vec<Stamp> = stamps
            .iter()
            .filter(|stamp| ctx.age(stamp.start) <= RETAIN.as_secs_f32())
            .copied()
            .collect();
        if recent.len() < 6 {
            continue;
        }
        let Some(m) = period(&recent, ctx.max_gap) else {
            continue;
        };
        let limit = 60.0_f32.min(m / 2.0);
        let short = recent
            .iter()
            .filter(|stamp| stamp.closed_after.is_some_and(|lasted| lasted <= limit))
            .count();
        if short * 10 < recent.len() * 7 {
            continue;
        }
        let n = recent.len();
        let (severity, title) = if poll {
            let title = format!(
                "{} checks {} about every {m:.0} s (known app update/poll)",
                proc.name, key.group
            );
            (Severity::Low, title)
        } else {
            let title = format!(
                "Repeated short connections to {} about every {:.0} s ({n} seen)",
                key.group, m
            );
            let severity = escalate(Severity::Low, proc, ctx.mem, ctx.now, ODD | FRESH | SECRET);
            (severity, title)
        };
        let latest = recent.last().map_or(0, |stamp| stamp.no);
        let text = format!(
            "{n} connections to {}:{} in 30 min, about every {m:.0} s; {}",
            key.group,
            key.port,
            cadence(ctx.gap)
        );
        let mut finding = Finding::of(
            "net.beacon",
            severity,
            proc,
            ctx.procs,
            key.group.clone(),
            title,
        )
        .evidence(latest.to_string(), text);
        finding.dest = Some(key.group.clone());
        let proto = if key.udp {
            sweeploom_core::NetProto::Udp
        } else {
            sweeploom_core::NetProto::Tcp
        };
        finding.service = Some(crate::netview::service(proto, key.port));
        finding.poll = poll;
        out.push(finding);
    }
}

#[derive(Default)]
struct Reach<'a> {
    proc: Option<&'a Proc>,
    public: HashSet<IpAddr>,
    lateral: HashSet<IpAddr>,
}

/// `net.fanout`: one actor reached many public hosts, or many local machines on admin ports.
pub(crate) fn fanout(ctx: &Ctx, out: &mut Vec<Finding>) {
    let skip = group::BROWSER | group::P2P_CALLS_GAMES | group::VPN | group::DOCKER_WSL;
    let mut by_actor: HashMap<&str, Reach> = HashMap::new();
    for (record, proc) in ctx.owned() {
        let Some(remote) = record.key.remote.filter(|_| !record.inbound) else {
            continue;
        };
        if ctx.age(record.last_seen) > WINDOW.as_secs_f32() {
            continue;
        }
        let reach = by_actor.entry(&proc.actor_key).or_default();
        reach.proc = Some(reach.proc.map_or(proc, |kept| {
            if kept.runtime >= proc.runtime {
                kept
            } else {
                proc
            }
        }));
        if public(remote.ip()) {
            reach.public.insert(remote.ip());
        } else if private(remote.ip()) && LATERAL_PORTS.contains(&remote.port()) {
            reach.lateral.insert(remote.ip());
        }
    }
    let bucket = ctx
        .now
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 300);
    for reach in by_actor.values() {
        let Some(proc) = reach.proc else {
            continue;
        };
        if proc.system || proc.is(skip) || !proc.judged() {
            continue;
        }
        let admin_tool = proc.is(group::SSH_TOOL) || proc.norm == "mstsc";
        let lateral_min = if admin_tool { 25 } else { 10 };
        let (severity, target, n, what) = if reach.lateral.len() >= lateral_min {
            (
                Severity::High,
                "lateral",
                reach.lateral.len(),
                "machines on the local network on admin ports",
            )
        } else if reach.public.len() >= 50 {
            (
                Severity::Medium,
                "public",
                reach.public.len(),
                "internet addresses",
            )
        } else {
            continue;
        };
        let title = format!("{} reached {n} {what} in 5 minutes", proc.name);
        let text = format!("{n} distinct {what} in 300 s; {}", cadence(ctx.gap));
        let finding = Finding::of("net.fanout", severity, proc, ctx.procs, target, title)
            .evidence(format!("{target}@{bucket}"), text);
        out.push(finding);
    }
}

/// `net.upload`: far more sent than received to one place. Needs byte counts.
pub(crate) fn upload(ctx: &Ctx, out: &mut Vec<Finding>) {
    if !ctx.info.bytes {
        return;
    }
    let skip = group::SYNC_BACKUP | group::BROWSER | group::CLOUD_CLI;
    let since = ctx.now.checked_sub(WINDOW).unwrap_or(ctx.now);
    let mut sums: HashMap<(&str, String), (&Proc, u64, u64)> = HashMap::new();
    for (record, proc) in ctx.owned() {
        let Some(remote) = public_remote(record) else {
            continue;
        };
        let Some((rx, tx)) = ctx.flows.window_bytes(record, since) else {
            continue;
        };
        let slot = sums
            .entry((&proc.actor_key, dest_of(record, remote)))
            .or_insert((proc, 0, 0));
        slot.1 += rx;
        slot.2 += tx;
    }
    for ((_, group_name), (proc, rx, tx)) in sums {
        // The real tools, by identity: a file named `git.exe` in Temp is not one.
        let named = ["git", "docker", "ssh", "backup-tools"]
            .iter()
            .any(|id| proc.ident.is_id(id));
        if proc.is(skip) || named || tx < 100_000_000 || tx < rx.saturating_mul(10) {
            continue;
        }
        let severity = escalate(Severity::Low, proc, ctx.mem, ctx.now, ODD | FRESH | SECRET);
        let mb = |bytes: u64| bytes / 1_000_000;
        let title = format!(
            "{} sent {} MB to {group_name} in 5 minutes",
            proc.name,
            mb(tx)
        );
        let text = format!("Sent {} MB, received {} MB in 300 s", mb(tx), mb(rx));
        let bucket = ctx
            .now
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() / 300);
        let mut finding = Finding::of(
            "net.upload",
            severity,
            proc,
            ctx.procs,
            group_name.clone(),
            title,
        )
        .evidence(bucket.to_string(), text);
        finding.dest = Some(group_name);
        out.push(finding);
    }
}
