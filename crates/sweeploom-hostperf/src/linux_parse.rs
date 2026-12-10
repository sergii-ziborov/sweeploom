//! Pure parsers of the Linux `/proc` and `/sys` files the source reads. Tested with fixtures on every
//! platform.

use std::collections::HashMap;

use crate::win::calc::Times;
use crate::{IfKind, MemParts, PageFile};

/// `/proc/stat`: whole-machine times, per-CPU line count, context switches, interrupts, runnable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    /// Times in clock ticks. `kernel` includes `idle` to match the Windows convention.
    pub times: Times,
    /// Logical CPUs (`cpuN` lines).
    pub cpus: usize,
    /// Context switches since boot.
    pub ctxt: u64,
    /// Interrupts since boot.
    pub intr: u64,
    /// Runnable threads now.
    pub running: Option<u32>,
}

fn num(text: Option<&str>) -> u64 {
    text.and_then(|t| t.parse().ok()).unwrap_or(0)
}

/// Parse `/proc/stat`.
#[must_use]
pub fn stat(text: &str) -> Stat {
    let mut out = Stat::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("cpu") => {
                let v: Vec<u64> = parts.map(|p| p.parse().unwrap_or(0)).collect();
                let get = |i: usize| v.get(i).copied().unwrap_or(0);
                let (user, nice, system, idle, iowait, irq, softirq, steal) = (
                    get(0),
                    get(1),
                    get(2),
                    get(3),
                    get(4),
                    get(5),
                    get(6),
                    get(7),
                );
                let idle_all = idle + iowait;
                out.times = Times {
                    idle: idle_all,
                    kernel: system + irq + softirq + steal + idle_all,
                    user: user + nice,
                    dpc: softirq,
                    interrupt: irq,
                    interrupts: 0,
                };
            }
            Some(name) if name.starts_with("cpu") => out.cpus += 1,
            Some("ctxt") => out.ctxt = num(parts.next()),
            Some("intr") => out.intr = num(parts.next()),
            Some("procs_running") => out.running = parts.next().and_then(|t| t.parse().ok()),
            _ => {}
        }
    }
    out
}

/// `key: value kB` pairs of `/proc/meminfo` in bytes.
#[must_use]
pub fn meminfo(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(':')?;
            let mut parts = rest.split_whitespace();
            let value: u64 = parts.next()?.parse().ok()?;
            let scale = if parts.next() == Some("kB") { 1024 } else { 1 };
            Some((key.trim().to_owned(), value * scale))
        })
        .collect()
}

/// Memory parts from `/proc/meminfo`: Used = total - available, Cache = Cached + Buffers +
/// SReclaimable - Shmem, Free, swap and commit (`Committed_AS` of `CommitLimit`).
#[must_use]
pub fn mem_parts(info: &HashMap<String, u64>) -> MemParts {
    let get = |key: &str| info.get(key).copied();
    let total = get("MemTotal").unwrap_or(0);
    let available = get("MemAvailable")
        .unwrap_or_else(|| get("MemFree").unwrap_or(0) + get("Cached").unwrap_or(0));
    let cache = (get("Cached").unwrap_or(0)
        + get("Buffers").unwrap_or(0)
        + get("SReclaimable").unwrap_or(0))
    .saturating_sub(get("Shmem").unwrap_or(0));
    let swap_total = get("SwapTotal");
    MemParts {
        total,
        available: available.min(total),
        free: get("MemFree"),
        cached: Some(cache),
        modified: get("Dirty").map(|d| d + get("Writeback").unwrap_or(0)),
        commit_used: get("Committed_AS"),
        commit_limit: get("CommitLimit"),
        paged_pool: get("Slab"),
        nonpaged_pool: get("SUnreclaim"),
        swap_total,
        swap_used: swap_total.map(|t| t.saturating_sub(get("SwapFree").unwrap_or(t))),
        ..MemParts::default()
    }
}

/// `some avg10` of `/proc/pressure/memory`.
#[must_use]
pub fn psi_some_avg10(text: &str) -> Option<f32> {
    let line = text.lines().find(|l| l.starts_with("some"))?;
    line.split_whitespace()
        .find_map(|part| part.strip_prefix("avg10="))?
        .parse()
        .ok()
}

/// Counters of `/proc/vmstat` by name.
#[must_use]
pub fn vmstat(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(' ')?;
            Some((key.to_owned(), value.trim().parse().ok()?))
        })
        .collect()
}

/// `(running, total)` threads of `/proc/loadavg`.
#[must_use]
pub fn loadavg(text: &str) -> Option<(u32, u32)> {
    let (running, total) = text.split_whitespace().nth(3)?.split_once('/')?;
    Some((running.parse().ok()?, total.parse().ok()?))
}

/// `(interface, rx bytes, tx bytes)` of `/proc/net/dev`.
#[must_use]
pub fn net_dev(text: &str) -> Vec<(String, u64, u64)> {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            let v: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|p| p.parse().ok())
                .collect();
            Some((name.trim().to_owned(), *v.first()?, *v.get(8)?))
        })
        .collect()
}

/// Kind of a Linux interface from its name and whether `/sys/class/net/<if>/wireless` exists.
#[must_use]
pub fn if_kind(name: &str, wireless: bool) -> IfKind {
    if wireless || name.starts_with("wl") {
        IfKind::Wifi
    } else if name.starts_with("ww") {
        IfKind::Cellular
    } else if ["tun", "tap", "wg", "ppp", "vpn"]
        .iter()
        .any(|p| name.starts_with(p))
    {
        IfKind::Vpn
    } else if name.starts_with("en") || name.starts_with("eth") {
        IfKind::Ethernet
    } else {
        IfKind::Other
    }
}

/// Swap areas of `/proc/swaps` (sizes in KiB there).
#[must_use]
pub fn swaps(text: &str) -> Vec<PageFile> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let v: Vec<&str> = line.split_whitespace().collect();
            let kib = |i: usize| v.get(i)?.parse::<u64>().ok().map(|k| k * 1024);
            Some(PageFile {
                path: (*v.first()?).to_owned(),
                size: kib(2)?,
                used: kib(3)?,
                peak: kib(3)?,
            })
        })
        .collect()
}

/// Default gateways from `/proc/net/route` per interface (little-endian hex addresses).
#[must_use]
pub fn gateways(text: &str) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for line in text.lines().skip(1) {
        let v: Vec<&str> = line.split_whitespace().collect();
        if v.len() < 3 || v[1] != "00000000" {
            continue;
        }
        if let Ok(raw) = u32::from_str_radix(v[2], 16) {
            let [a, b, c, d] = raw.to_le_bytes();
            out.entry(v[0].to_owned())
                .or_default()
                .push(format!("{a}.{b}.{c}.{d}"));
        }
    }
    out
}

/// `nameserver` lines of `/etc/resolv.conf`.
#[must_use]
pub fn nameservers(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .map(|rest| rest.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `(model, packages, physical cores, logical)` of `/proc/cpuinfo`.
#[must_use]
pub fn cpuinfo(text: &str) -> (Option<String>, u32, u32, u32) {
    let mut model = None;
    let (mut logical, mut cores, mut packages) = (
        0,
        std::collections::HashSet::new(),
        std::collections::HashSet::new(),
    );
    let (mut package, mut core) = (String::new(), String::new());
    for line in text.lines().chain(std::iter::once("")) {
        let Some((key, value)) = line.split_once(':') else {
            if !core.is_empty() {
                cores.insert((package.clone(), core.clone()));
            }
            core.clear();
            continue;
        };
        match key.trim() {
            "processor" => logical += 1,
            "model name" | "Model" if model.is_none() => model = Some(value.trim().to_owned()),
            "physical id" => {
                package = value.trim().to_owned();
                packages.insert(package.clone());
            }
            "core id" => core = value.trim().to_owned(),
            _ => {}
        }
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(0);
    let logical = count(logical);
    let physical = if cores.is_empty() {
        logical
    } else {
        count(cores.len())
    };
    (model, count(packages.len()).max(1), physical, logical)
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
