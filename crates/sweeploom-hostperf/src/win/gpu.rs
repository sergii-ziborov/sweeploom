//! GPU engines and memory from PDH (`GPU Engine`, `GPU Adapter Memory`, `GPU Process Memory`).
//! Names, kinds, sizes, drivers, problems and resets come from `gpu_facts` (kernel adapter list,
//! DirectX registry, Plug and Play, event log), cached there. The 500-instance engine query costs
//! a few milliseconds, so the sampler only asks while a GPU view is on screen. The counters are
//! parsed here; `gpu_build` turns them into a reading and tells the NPU apart.

use super::calc::EngineSample;
use super::gpu_build::{self, AdapterMem};
use super::gpu_facts::FactsCache;
use super::gpu_match;
use super::gpu_split::ProcMem;
use super::pdh::{Counter, Query};
use crate::{GpuNow, gpu_instance, gpu_luid, gpu_process_instance, now_ms};

struct Counters {
    query: Query,
    engines: Counter,
    dedicated: Counter,
    shared: Counter,
    proc_dedicated: Counter,
    proc_shared: Counter,
    proc_committed: Counter,
}

/// State between readings.
pub struct GpuReader {
    pdh: Option<Counters>,
    facts: FactsCache,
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

fn key(luid: &str) -> String {
    luid.to_ascii_uppercase().replace("0X", "0x")
}

/// The engine rows, parsed.
fn engine_samples(q: &Query, pdh: &Counters) -> Vec<EngineSample> {
    q.array(pdh.engines)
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
        .collect()
}

/// `\GPU Adapter Memory(*)` rows, by adapter.
fn adapter_memory(q: &Query, pdh: &Counters) -> AdapterMem {
    let rows = |counter| -> Vec<(String, u64)> {
        q.array(counter)
            .into_iter()
            .filter_map(|(name, bytes)| Some((key(&gpu_luid(&name)?), bytes.max(0.0) as u64)))
            .collect()
    };
    AdapterMem {
        dedicated: rows(pdh.dedicated),
        shared: rows(pdh.shared),
    }
}

/// `\GPU Process Memory(*)` rows, by process and adapter.
fn process_memory(q: &Query, pdh: &Counters) -> ProcMem {
    let mut out = ProcMem::default();
    for (slot, counter) in [pdh.proc_dedicated, pdh.proc_shared, pdh.proc_committed]
        .into_iter()
        .enumerate()
    {
        for (name, bytes) in q.array(counter) {
            if let Some((pid, luid)) = gpu_process_instance(&name) {
                out.add(pid, &key(&luid), slot, bytes.max(0.0) as u64);
            }
        }
    }
    out
}

impl GpuReader {
    /// Nothing opened yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pdh: None,
            facts: FactsCache::default(),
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
        let pdh = self.pdh.as_mut()?;
        pdh.query.collect();
        if pdh.query.collections() < 2 {
            return None;
        }
        let q = &pdh.query;
        let samples = engine_samples(q, pdh);
        let mem = adapter_memory(q, pdh);
        let facts = self.facts.get(&samples, &mem);
        let mut now = gpu_build::build(
            samples,
            &mem,
            &process_memory(q, pdh),
            &facts.by_luid,
            now_ms() / 1000,
        );
        gpu_match::finish(&mut now, facts);
        Some(now)
    }
}

impl Default for GpuReader {
    fn default() -> Self {
        Self::new()
    }
}
