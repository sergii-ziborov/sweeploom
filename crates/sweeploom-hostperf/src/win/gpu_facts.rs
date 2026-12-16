//! What the GPU counters do not say, cached: the kernel adapter list with kinds and sizes, the
//! DirectX registry names, Plug and Play names, drivers and problem codes, and driver resets.
//! Costs are kept off the sample: the kernel list is read when the adapter ids change or every
//! 10 minutes (each new adapter is asked once), Plug and Play every 60 s, problem codes every
//! 10 s, and the event log on its own thread every 10 minutes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

use super::calc::EngineSample;
use super::ffi;
use super::gpu_build::{AdapterMem, Known};
use super::gpu_match::{self, Facts, KmtAdapter, PnpDevice};
use super::tdr::TdrWorker;
use super::{kmt, pnp};

/// The kernel list and the DirectX registry are read again this often.
const KMT_EVERY: Duration = Duration::from_secs(600);
/// Plug and Play devices, names and drivers are read again this often.
const PNP_EVERY: Duration = Duration::from_secs(60);
/// Problem codes are read again this often.
const STATUS_EVERY: Duration = Duration::from_secs(10);

/// `HKLM\SOFTWARE\Microsoft\DirectX\{...}`: `AdapterLuid`, `Description`, memory sizes.
pub fn registry() -> HashMap<String, Known> {
    let root = r"SOFTWARE\Microsoft\DirectX";
    let mut out = HashMap::new();
    for sub in ffi::reg_subkeys(root) {
        let key = format!(r"{root}\{sub}");
        let Some(luid) = ffi::reg_number(&key, "AdapterLuid") else {
            continue;
        };
        let text = format!("0x{:08X}_0x{:08X}", luid >> 32, luid & 0xFFFF_FFFF);
        out.insert(
            text,
            Known {
                name: ffi::reg_text(&key, "Description"),
                dedicated: ffi::reg_number(&key, "DedicatedVideoMemory").filter(|b| *b > 0),
                shared: ffi::reg_number(&key, "SharedSystemMemory").filter(|b| *b > 0),
                ..Known::default()
            },
        );
    }
    out
}

fn due(at: Option<Instant>, now: Instant, every: Duration) -> bool {
    at.is_none_or(|at| now.saturating_duration_since(at) >= every)
}

/// The cache. One per GPU reader, on the sampling thread.
#[derive(Default)]
pub struct FactsCache {
    luids: BTreeSet<String>,
    kmt: Vec<KmtAdapter>,
    kmt_at: Option<Instant>,
    registry: HashMap<String, Known>,
    pnp: Vec<PnpDevice>,
    pnp_at: Option<Instant>,
    status_at: Option<Instant>,
    tdr: TdrWorker,
    facts: Facts,
}

impl FactsCache {
    /// The facts for this reading; refreshed only when something is due or the adapter ids in
    /// the counters changed.
    pub fn get(&mut self, samples: &[EngineSample], mem: &AdapterMem) -> &Facts {
        let now = Instant::now();
        let mut dirty = false;
        let luids: BTreeSet<&str> = samples
            .iter()
            .map(|s| s.luid.as_str())
            .chain(
                mem.dedicated
                    .iter()
                    .chain(&mem.shared)
                    .map(|(l, _)| l.as_str()),
            )
            .collect();
        let changed = !luids
            .iter()
            .copied()
            .eq(self.luids.iter().map(String::as_str));
        if changed || due(self.kmt_at, now, KMT_EVERY) {
            self.luids = luids.into_iter().map(str::to_owned).collect();
            let cached: HashMap<String, KmtAdapter> = self
                .kmt
                .iter()
                .map(|a| (a.luid.clone(), a.clone()))
                .collect();
            self.kmt = kmt::adapters(&cached).unwrap_or_default();
            self.registry = registry();
            self.kmt_at = Some(now);
            dirty = true;
        }
        if due(self.pnp_at, now, PNP_EVERY) {
            self.pnp = pnp::devices();
            self.pnp_at = Some(now);
            self.status_at = Some(now);
            dirty = true;
        } else if due(self.status_at, now, STATUS_EVERY) {
            dirty |= pnp::refresh_problems(&mut self.pnp);
            self.status_at = Some(now);
        }
        let resets = self.tdr.poll(now).copied();
        dirty |= resets != self.facts.resets;
        if dirty {
            self.facts = gpu_match::match_facts(
                &self.kmt,
                &self.pnp,
                &self.registry,
                &engine_kinds(samples),
            );
            self.facts.resets = resets;
        }
        &self.facts
    }
}

/// The engine types seen per adapter id, sorted.
fn engine_kinds(samples: &[EngineSample]) -> HashMap<String, Vec<String>> {
    let mut sets: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for s in samples {
        sets.entry(s.luid.as_str())
            .or_default()
            .insert(s.kind.as_str());
    }
    sets.into_iter()
        .map(|(luid, kinds)| {
            (
                luid.to_owned(),
                kinds.into_iter().map(str::to_owned).collect(),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "gpu_facts_tests.rs"]
mod tests;
