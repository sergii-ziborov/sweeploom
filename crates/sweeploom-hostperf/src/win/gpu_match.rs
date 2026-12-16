//! Matching kernel adapters (D3DKMT) to Plug and Play devices, and what follows from the match:
//! kind, name, sizes, driver and problem code per adapter id, devices that are not running, and
//! where driver resets are shown. Pure code over plain data, so every platform tests it; the
//! Windows calls are in `kmt`, `pnp` and `tdr`, and the cache in `gpu_facts`.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::gpu_build::Known;
use crate::gpu_kind::{bits, classify};
use crate::{AdapterKind, DriverInfo, GpuAdapter, GpuIssue, GpuNow};

/// One adapter as the kernel lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KmtAdapter {
    /// Adapter id, `0x00000000_0x00010F0B`, as the GPU counters write it.
    pub luid: String,
    /// `D3DKMT_ADAPTERTYPE` bits (see [`bits`]).
    pub type_bits: Option<u32>,
    /// PCI vendor id.
    pub ven: Option<u32>,
    /// PCI device id.
    pub dev: Option<u32>,
    /// PCI subsystem: subsystem id in the high 16 bits, subsystem vendor in the low 16, as in
    /// `SUBSYS_233E17AA`.
    pub subsys: Option<u32>,
    /// Dedicated video memory, bytes.
    pub dedicated: Option<u64>,
    /// Shared system memory, bytes.
    pub shared: Option<u64>,
}

/// One present display or compute-accelerator device as Plug and Play lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PnpDevice {
    /// Instance id, `PCI\VEN_8086&DEV_7D41&SUBSYS_233E17AA&REV_00\3&11583659&0&10`.
    pub id: String,
    /// Filed under compute accelerators (an NPU), not display adapters.
    pub accelerator: bool,
    /// PCI vendor id from the instance id.
    pub ven: Option<u32>,
    /// PCI device id from the instance id.
    pub dev: Option<u32>,
    /// PCI subsystem from the instance id.
    pub subsys: Option<u32>,
    /// Driver description, such as "Intel(R) AI Boost".
    pub name: Option<String>,
    /// Driver version, date and provider.
    pub driver: DriverInfo,
    /// Device Manager problem code, when the device has one.
    pub problem: Option<u32>,
}

/// Display driver resets (event 4101) in the last 30 days.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResetLog {
    /// How many (at most 1000).
    pub count: u32,
    /// When the last one happened, unix seconds, when its time could be read.
    pub last_unix: Option<u64>,
}

/// Everything known about the adapters apart from the counters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Per adapter id.
    pub by_luid: HashMap<String, Known>,
    /// Present devices with a problem and no running adapter.
    pub offline: Vec<GpuAdapter>,
    /// Driver resets, once the event log has been read.
    pub resets: Option<ResetLog>,
}

/// `(vendor, device, subsystem)` from the `VEN_`, `DEV_` and `SUBSYS_` parts of an instance id.
#[must_use]
pub fn pci_ids(id: &str) -> (Option<u32>, Option<u32>, Option<u32>) {
    let upper = id.to_ascii_uppercase();
    let hex = |key: &str, len: usize| {
        let at = upper.find(key)? + key.len();
        let digits: String = upper
            .get(at..)?
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .take(len)
            .collect();
        (digits.len() == len)
            .then(|| u32::from_str_radix(&digits, 16).ok())
            .flatten()
    };
    (hex("VEN_", 4), hex("DEV_", 4), hex("SUBSYS_", 8))
}

/// The readable part of a `DeviceDesc` such as `@oem5.inf,%npu%;Intel(R) AI Boost`.
#[must_use]
pub fn desc_text(raw: &str) -> String {
    raw.rsplit(';').next().unwrap_or(raw).trim().to_owned()
}

/// The strings of a NUL-separated, double-NUL-terminated UTF-16 list.
#[must_use]
pub fn multi_sz(units: &[u16]) -> Vec<String> {
    units
        .split(|u| *u == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn same_triple(k: &KmtAdapter, p: &PnpDevice) -> bool {
    k.ven.is_some() && (k.ven, k.dev, k.subsys) == (p.ven, p.dev, p.subsys)
}

fn same_pair(k: &KmtAdapter, p: &PnpDevice) -> bool {
    k.ven.is_some() && k.dev.is_some() && (k.ven, k.dev) == (p.ven, p.dev)
}

fn has_neural(kinds: &[String]) -> bool {
    kinds.iter().any(|k| k.eq_ignore_ascii_case("Neural"))
}

/// Which device goes with which adapter id. First the same vendor, device and subsystem, then
/// the same vendor and device; equal ids are taken in order. Last, a lone accelerator left over
/// goes to the lone adapter left over that runs Neural engines and is compute-only (or that the
/// kernel did not list): an NPU that is not on PCI.
fn pair(
    kmt: &[KmtAdapter],
    pnp: &[PnpDevice],
    engines: &HashMap<String, Vec<String>>,
) -> HashMap<String, usize> {
    let mut taken = vec![false; pnp.len()];
    let mut out: HashMap<String, usize> = HashMap::new();
    for rule in [
        same_triple as fn(&KmtAdapter, &PnpDevice) -> bool,
        same_pair,
    ] {
        for k in kmt {
            let software = k.type_bits.is_some_and(|b| b & bits::SOFTWARE != 0);
            if software || out.contains_key(&k.luid) {
                continue;
            }
            if let Some(j) = (0..pnp.len()).find(|&j| !taken[j] && rule(k, &pnp[j])) {
                taken[j] = true;
                out.insert(k.luid.clone(), j);
            }
        }
    }
    let free: Vec<usize> = (0..pnp.len())
        .filter(|&j| !taken[j] && pnp[j].accelerator)
        .collect();
    let candidates: Vec<&String> = engines
        .iter()
        .filter(|(luid, kinds)| {
            let kernel = kmt.iter().find(|k| &k.luid == *luid);
            let compute =
                kernel.is_none_or(|k| k.type_bits.is_some_and(|b| b & bits::COMPUTE_ONLY != 0));
            !out.contains_key(*luid) && has_neural(kinds) && compute
        })
        .map(|(luid, _)| luid)
        .collect();
    if let ([j], [luid]) = (free.as_slice(), candidates.as_slice()) {
        out.insert((*luid).clone(), *j);
    }
    out
}

/// Kind, name, sizes, driver and problem of every adapter id the kernel, the DirectX registry or
/// the counters know; and the devices with a problem that no adapter id took. `registry` is the
/// DirectX adapter list (name and sizes); `engines` are the engine types seen per adapter id.
#[must_use]
pub fn match_facts(
    kmt: &[KmtAdapter],
    pnp: &[PnpDevice],
    registry: &HashMap<String, Known>,
    engines: &HashMap<String, Vec<String>>,
) -> Facts {
    let paired = pair(kmt, pnp, engines);
    let luids: BTreeSet<&String> = kmt
        .iter()
        .map(|k| &k.luid)
        .chain(registry.keys())
        .chain(engines.keys())
        .collect();
    let mut by_luid = HashMap::new();
    for luid in luids {
        let k = kmt.iter().find(|k| &k.luid == luid);
        let r = registry.get(luid);
        let p = paired.get(luid).map(|&j| &pnp[j]);
        let dedicated = k
            .and_then(|k| k.dedicated)
            .filter(|b| *b > 0)
            .or_else(|| r.and_then(|r| r.dedicated));
        let shared = k
            .and_then(|k| k.shared)
            .filter(|b| *b > 0)
            .or_else(|| r.and_then(|r| r.shared));
        let kinds: Vec<&str> = engines
            .get(luid)
            .map_or_else(Vec::new, |v| v.iter().map(String::as_str).collect());
        let accelerator = p.is_some_and(|p| p.accelerator);
        let kind = (k.is_some() || p.is_some()).then(|| {
            classify(
                k.and_then(|k| k.type_bits),
                dedicated,
                shared,
                &kinds,
                accelerator,
            )
        });
        let known = Known {
            name: r
                .and_then(|r| r.name.clone())
                .or_else(|| p.and_then(|p| p.name.clone())),
            dedicated,
            shared,
            kind,
            driver: p.map(|p| p.driver.clone()).unwrap_or_default(),
            problem: p.and_then(|p| p.problem),
            pnp_id: p.map(|p| p.id.clone()),
        };
        by_luid.insert(luid.clone(), known);
    }
    let used: HashSet<usize> = paired.values().copied().collect();
    let offline = pnp
        .iter()
        .enumerate()
        .filter(|(j, p)| !used.contains(j) && p.problem.is_some_and(|c| c > 0))
        .map(|(_, p)| offline_device(p))
        .collect();
    Facts {
        by_luid,
        offline,
        resets: None,
    }
}

fn offline_device(p: &PnpDevice) -> GpuAdapter {
    GpuAdapter {
        name: p.name.clone(),
        kind: if p.accelerator {
            AdapterKind::Npu
        } else {
            AdapterKind::Unknown
        },
        driver: p.driver.clone(),
        issues: vec![GpuIssue::Problem {
            code: p.problem.unwrap_or(0),
        }],
        pnp_id: Some(p.id.clone()),
        ..GpuAdapter::default()
    }
}

/// Add what the counters cannot say to a reading: the devices that are not running, and driver
/// resets. A reset event does not say which adapter reset, so it goes to the graphics adapter
/// when there is one, otherwise to the first discrete one.
pub fn finish(now: &mut GpuNow, facts: &Facts) {
    now.offline.clone_from(&facts.offline);
    let Some(log) = facts.resets.filter(|l| l.count > 0) else {
        return;
    };
    let real: Vec<usize> = (0..now.adapters.len())
        .filter(|&i| {
            matches!(
                now.adapters[i].kind,
                AdapterKind::Integrated | AdapterKind::Discrete
            )
        })
        .collect();
    let target = if let [only] = real.as_slice() {
        Some(*only)
    } else {
        real.iter()
            .copied()
            .find(|&i| now.adapters[i].kind == AdapterKind::Discrete)
            .or_else(|| real.first().copied())
    };
    if let Some(i) = target {
        now.adapters[i].issues.push(GpuIssue::Resets {
            count: log.count,
            last_unix: log.last_unix.unwrap_or(0),
        });
    }
}

#[cfg(test)]
#[path = "gpu_match_tests.rs"]
mod tests;
