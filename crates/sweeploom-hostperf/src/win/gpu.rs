//! GPU engines and memory from PDH (`GPU Engine`, `GPU Adapter Memory`, `GPU Process Memory`), and
//! adapter names and sizes from the DirectX adapter list in the registry. The 500-instance engine
//! query costs a few milliseconds, so the sampler only asks while a GPU view is on screen.

use std::collections::HashMap;

use super::calc::{self, EngineSample};
use super::ffi;
use super::pdh::{Counter, Query};
use crate::{GpuAdapter, GpuNow, gpu_instance, gpu_luid, gpu_process_instance};

struct Counters {
    query: Query,
    engines: Counter,
    dedicated: Counter,
    shared: Counter,
    proc_dedicated: Counter,
    proc_shared: Counter,
    proc_committed: Counter,
}

/// Name and sizes of one adapter from the registry.
#[derive(Clone, Debug, Default)]
struct Known {
    name: Option<String>,
    dedicated: Option<u64>,
    shared: Option<u64>,
}

/// State between readings.
pub struct GpuReader {
    pdh: Option<Counters>,
    known: Option<HashMap<String, Known>>,
}

fn counters() -> Option<Counters> {
    let mut query = Query::new()?;
    let engines = query.add(r"\GPU Engine(*)\Utilization Percentage");
    if !query.has(engines) {
        return None;
    }
    Some(Counters {
        engines,
        dedicated: query.add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
        shared: query.add(r"\GPU Adapter Memory(*)\Shared Usage"),
        proc_dedicated: query.add(r"\GPU Process Memory(*)\Dedicated Usage"),
        proc_shared: query.add(r"\GPU Process Memory(*)\Shared Usage"),
        proc_committed: query.add(r"\GPU Process Memory(*)\Total Committed"),
        query,
    })
}

/// `HKLM\SOFTWARE\Microsoft\DirectX\{...}`: `AdapterLuid`, `Description`, memory sizes.
fn known() -> HashMap<String, Known> {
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
            },
        );
    }
    out
}

fn key(luid: &str) -> String {
    luid.to_ascii_uppercase().replace("0X", "0x")
}

impl GpuReader {
    /// Nothing opened yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pdh: None,
            known: None,
        }
    }

    /// The GPU counters exist on this machine.
    pub fn present(&mut self) -> bool {
        if self.pdh.is_none() {
            self.pdh = counters();
        }
        self.pdh.is_some()
    }

    /// One reading; `None` on the first call (rates need two collections) or without counters.
    pub fn read(&mut self) -> Option<GpuNow> {
        if !self.present() {
            return None;
        }
        let known = self.known.get_or_insert_with(known).clone();
        let pdh = self.pdh.as_mut()?;
        pdh.query.collect();
        if pdh.query.collections() < 2 {
            return None;
        }
        let q = &pdh.query;
        let samples: Vec<EngineSample> = q
            .array(pdh.engines)
            .into_iter()
            .filter_map(|(name, pct)| {
                let (pid, kind) = gpu_instance(&name)?;
                Some(EngineSample {
                    pid,
                    luid: key(&gpu_luid(&name)?),
                    kind,
                    pct: pct as f32,
                })
            })
            .collect();
        let engines = calc::engine_sums(samples.iter());
        let mut now = GpuNow {
            total_pct: calc::busiest(&engines),
            engines,
            adapters: adapters(q, pdh, &samples, &known),
            per_pid: calc::per_process(&samples),
        };
        process_memory(q, pdh, &mut now);
        Some(now)
    }
}

impl Default for GpuReader {
    fn default() -> Self {
        Self::new()
    }
}

fn entry<'a>(
    map: &'a mut HashMap<String, GpuAdapter>,
    known: &HashMap<String, Known>,
    luid: String,
) -> &'a mut GpuAdapter {
    map.entry(luid.clone()).or_insert_with(|| {
        let info = known.get(&luid).cloned().unwrap_or_default();
        GpuAdapter {
            name: info.name,
            dedicated_total: info.dedicated,
            shared_total: info.shared,
            luid,
            ..GpuAdapter::default()
        }
    })
}

fn adapters(
    q: &Query,
    pdh: &Counters,
    samples: &[EngineSample],
    known: &HashMap<String, Known>,
) -> Vec<GpuAdapter> {
    let mut by_luid: HashMap<String, GpuAdapter> = HashMap::new();
    for (name, bytes) in q.array(pdh.dedicated) {
        if let Some(luid) = gpu_luid(&name) {
            let a = entry(&mut by_luid, known, key(&luid));
            a.dedicated_used = Some(a.dedicated_used.unwrap_or(0) + bytes.max(0.0) as u64);
        }
    }
    for (name, bytes) in q.array(pdh.shared) {
        if let Some(luid) = gpu_luid(&name) {
            let a = entry(&mut by_luid, known, key(&luid));
            a.shared_used = Some(a.shared_used.unwrap_or(0) + bytes.max(0.0) as u64);
        }
    }
    let mut luids: Vec<String> = samples.iter().map(|s| s.luid.clone()).collect();
    luids.sort_unstable();
    luids.dedup();
    for luid in luids {
        let engines = calc::engine_sums(samples.iter().filter(|s| s.luid == luid));
        let a = entry(&mut by_luid, known, luid);
        a.total_pct = calc::busiest(&engines);
        a.engines = engines.into_iter().filter(|e| e.pct >= 0.05).collect();
    }
    let mut out: Vec<GpuAdapter> = by_luid
        .into_values()
        .filter(|a| {
            let busy = a.dedicated_used.is_some_and(|b| b > 0) || a.total_pct > 0.0;
            let software = a
                .name
                .as_deref()
                .is_some_and(|n| n.contains("Basic Render"));
            busy || (a.name.is_some() && !software)
        })
        .collect();
    out.sort_by(|a, b| a.luid.cmp(&b.luid));
    out
}

fn process_memory(q: &Query, pdh: &Counters, now: &mut GpuNow) {
    let mut sums: HashMap<u32, [u64; 3]> = HashMap::new();
    for (slot, counter) in [pdh.proc_dedicated, pdh.proc_shared, pdh.proc_committed]
        .into_iter()
        .enumerate()
    {
        for (name, bytes) in q.array(counter) {
            if let Some((pid, _)) = gpu_process_instance(&name) {
                sums.entry(pid).or_default()[slot] += bytes.max(0.0) as u64;
            }
        }
    }
    for proc in &mut now.per_pid {
        if let Some([dedicated, shared, committed]) = sums.get(&proc.pid) {
            proc.dedicated = Some(*dedicated);
            proc.shared = Some(*shared);
            proc.committed = Some(*committed);
        }
    }
}
