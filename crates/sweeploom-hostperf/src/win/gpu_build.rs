//! Builds a [`GpuNow`] from parsed GPU counter rows: graphics adapters and the NPU are told apart,
//! each gets its kind, memory, processes and issues. Pure code over plain data, so every platform
//! tests it; `gpu.rs` only reads the counters and hands them over.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::calc::{self, EngineSample};
use super::gpu_split::{self, ProcMem};
use crate::gpu_kind::{classify, device_issues};
use crate::{AdapterKind, DriverInfo, GpuAdapter, GpuIssue, GpuNow};

/// What is known of one adapter apart from the counters: registry name and sizes, and (once the
/// kernel and Plug and Play are asked) kind, driver and problem code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Marketing name.
    pub name: Option<String>,
    /// Dedicated memory in all, bytes.
    pub dedicated: Option<u64>,
    /// Shared memory in all, bytes.
    pub shared: Option<u64>,
    /// Kind, when the kernel said; otherwise it is worked out from sizes and engines.
    pub kind: Option<AdapterKind>,
    /// Driver version, date, provider.
    pub driver: DriverInfo,
    /// Device Manager problem code.
    pub problem: Option<u32>,
    /// Plug and Play instance id.
    pub pnp_id: Option<String>,
}

/// `\GPU Adapter Memory(*)` rows summed per adapter, in bytes: `(luid, bytes)`.
#[derive(Clone, Debug, Default)]
pub struct AdapterMem {
    /// Dedicated usage.
    pub dedicated: Vec<(String, u64)>,
    /// Shared usage.
    pub shared: Vec<(String, u64)>,
}

fn is_basic_render(a: &GpuAdapter) -> bool {
    a.name
        .as_deref()
        .is_some_and(|n| n.contains("Basic Render"))
}

/// One adapter object per adapter id seen anywhere in the counters, with names, sizes, memory in
/// use and kind. Loads, processes and issues come later.
fn base(
    samples: &[EngineSample],
    mem: &AdapterMem,
    known: &HashMap<String, Known>,
) -> BTreeMap<String, GpuAdapter> {
    let mut engines: HashMap<&str, HashSet<&str>> = HashMap::new();
    for s in samples {
        engines
            .entry(s.luid.as_str())
            .or_default()
            .insert(s.kind.as_str());
    }
    let mut map: BTreeMap<String, GpuAdapter> = BTreeMap::new();
    let luids = samples.iter().map(|s| &s.luid).chain(
        mem.dedicated
            .iter()
            .chain(&mem.shared)
            .map(|(luid, _)| luid),
    );
    for luid in luids {
        map.entry(luid.clone()).or_insert_with(|| {
            let info = known.get(luid).cloned().unwrap_or_default();
            let mut kinds: Vec<&str> = engines
                .get(luid.as_str())
                .map_or_else(Vec::new, |s| s.iter().copied().collect());
            kinds.sort_unstable();
            let mut a = GpuAdapter {
                luid: luid.clone(),
                name: info.name,
                dedicated_total: info.dedicated,
                shared_total: info.shared,
                driver: info.driver,
                pnp_id: info.pnp_id,
                ..GpuAdapter::default()
            };
            a.kind = info
                .kind
                .unwrap_or_else(|| classify(None, info.dedicated, info.shared, &kinds, false));
            if is_basic_render(&a) {
                a.kind = AdapterKind::Software;
            }
            a
        });
    }
    for (luid, bytes) in &mem.dedicated {
        if let Some(a) = map.get_mut(luid) {
            a.dedicated_used = Some(a.dedicated_used.unwrap_or(0) + bytes);
        }
    }
    for (luid, bytes) in &mem.shared {
        if let Some(a) = map.get_mut(luid) {
            a.shared_used = Some(a.shared_used.unwrap_or(0) + bytes);
        }
    }
    map
}

/// Load, engines, processes and issues of one adapter.
fn fill(
    a: &mut GpuAdapter,
    samples: &[EngineSample],
    procmem: &ProcMem,
    problem: Option<u32>,
    now_unix: u64,
) {
    let own = calc::engine_sums(samples.iter().filter(|s| s.luid == a.luid));
    a.total_pct = calc::busiest(&own);
    a.engines = own.into_iter().filter(|e| e.pct >= 0.05).collect();
    let luid = a.luid.clone();
    a.procs = gpu_split::procs_for(samples, &|l| l == luid, procmem);
    a.issues = device_issues(a, problem, now_unix);
}

/// Worth listing: busy, or named (a software renderer only when busy).
fn keep(a: &GpuAdapter) -> bool {
    let busy = a.dedicated_used.is_some_and(|b| b > 0) || a.total_pct > 0.0;
    busy || (a.name.is_some() && a.kind != AdapterKind::Software)
}

/// The graphics adapters to list. When no real adapter is left the Basic Render Driver is listed
/// too, flagged [`GpuIssue::BasicRenderOnly`]. "Real" means anything but software and the NPU, an
/// adapter of unknown kind included.
fn graphics(all: Vec<GpuAdapter>) -> Vec<GpuAdapter> {
    let real = |a: &GpuAdapter| !matches!(a.kind, AdapterKind::Software | AdapterKind::Npu);
    let any_real = all.iter().any(|a| keep(a) && real(a));
    let mut out: Vec<GpuAdapter> = all
        .into_iter()
        .filter(|a| keep(a) || (!any_real && is_basic_render(a)))
        .collect();
    if !any_real {
        for a in out.iter_mut().filter(|a| is_basic_render(a)) {
            a.issues.push(GpuIssue::BasicRenderOnly);
        }
    }
    out
}

/// One GPU reading from parsed counters. The NPU is left out of the totals, the engines, the
/// adapters and the process list; it is `npu`.
#[must_use]
pub fn build(
    samples: Vec<EngineSample>,
    mem: &AdapterMem,
    procmem: &ProcMem,
    known: &HashMap<String, Known>,
    now_unix: u64,
) -> GpuNow {
    let mut by_luid = base(&samples, mem, known);
    let kinds: HashMap<String, AdapterKind> =
        by_luid.iter().map(|(l, a)| (l.clone(), a.kind)).collect();
    let npu_set = gpu_split::npu_luids(&samples, &kinds);
    for a in by_luid.values_mut() {
        if npu_set.contains(&a.luid) {
            a.kind = AdapterKind::Npu;
        }
        let problem = known.get(&a.luid).and_then(|k| k.problem);
        fill(a, &samples, procmem, problem, now_unix);
    }
    let (npus, gpus): (Vec<GpuAdapter>, Vec<GpuAdapter>) = by_luid
        .into_values()
        .partition(|a| a.kind == AdapterKind::Npu);
    // An NPU the counters list stays listed when idle and unnamed, so its tile does not come and go.
    let npu = match npus.iter().position(keep) {
        Some(i) => npus.into_iter().nth(i),
        None => npus.into_iter().next(),
    };
    let (gpu_samples, _) = gpu_split::split(samples, &npu_set);
    let engines = calc::engine_sums(gpu_samples.iter());
    let mut per_pid = calc::per_process(&gpu_samples);
    procmem.fill(&mut per_pid, &|l| !npu_set.contains(l));
    GpuNow {
        total_pct: calc::busiest(&engines),
        engines,
        adapters: graphics(gpus),
        per_pid,
        npu,
        offline: Vec::new(),
    }
}
