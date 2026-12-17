//! Telling the NPU's counters from the graphics adapters', and the per-process memory of each.
//! Pure code over parsed counter rows, so every platform tests it.

use std::collections::{HashMap, HashSet};

use super::calc::{self, EngineSample};
use crate::{AdapterKind, GpuProc};

/// Most processes listed for one adapter.
pub const MAX_PROCS: usize = 64;
/// A process with no load is listed when it holds at least this much memory (dedicated + shared).
pub const MIN_IDLE_MEM: u64 = 8 << 20;

/// The adapters that are NPUs: those `kinds` says so, and any adapter whose engines are all
/// "Neural", whatever `kinds` says (no graphics adapter has only Neural engines, and an NPU that
/// was idle when its kind was worked out may have been taken for a compute-only GPU).
#[must_use]
pub fn npu_luids(
    samples: &[EngineSample],
    kinds: &HashMap<String, AdapterKind>,
) -> HashSet<String> {
    let mut out: HashSet<String> = kinds
        .iter()
        .filter(|(_, kind)| **kind == AdapterKind::Npu)
        .map(|(luid, _)| luid.clone())
        .collect();
    let mut by_luid: HashMap<&str, bool> = HashMap::new();
    for s in samples {
        let all_neural = by_luid.entry(s.luid.as_str()).or_insert(true);
        *all_neural &= s.kind == "Neural";
    }
    out.extend(
        by_luid
            .into_iter()
            .filter(|(_, neural)| *neural)
            .map(|(luid, _)| luid.to_owned()),
    );
    out
}

/// `(graphics samples, NPU samples)`.
#[must_use]
pub fn split(
    samples: Vec<EngineSample>,
    npu: &HashSet<String>,
) -> (Vec<EngineSample>, Vec<EngineSample>) {
    samples.into_iter().partition(|s| !npu.contains(&s.luid))
}

/// Memory per `(process, adapter)` from `\GPU Process Memory(*)`: dedicated, shared, committed.
#[derive(Clone, Debug, Default)]
pub struct ProcMem {
    by_pid_luid: HashMap<(u32, String), [u64; 3]>,
}

impl ProcMem {
    /// Add `bytes` to one of the three slots (0 dedicated, 1 shared, 2 committed).
    pub fn add(&mut self, pid: u32, luid: &str, slot: usize, bytes: u64) {
        if let Some(cell) = self
            .by_pid_luid
            .entry((pid, luid.to_owned()))
            .or_default()
            .get_mut(slot)
        {
            *cell += bytes;
        }
    }

    /// The three slots of `pid` summed over the adapters `luids` accepts; `None` when it has none.
    fn sum(&self, pid: u32, luids: &dyn Fn(&str) -> bool) -> Option<[u64; 3]> {
        let mut found = false;
        let mut total = [0_u64; 3];
        for ((p, luid), mem) in &self.by_pid_luid {
            if *p == pid && luids(luid) {
                found = true;
                for (t, m) in total.iter_mut().zip(mem) {
                    *t += m;
                }
            }
        }
        found.then_some(total)
    }

    /// Fill the memory of `procs` from the adapters `luids` accepts.
    pub fn fill(&self, procs: &mut [GpuProc], luids: &dyn Fn(&str) -> bool) {
        for proc in procs {
            if let Some([dedicated, shared, committed]) = self.sum(proc.pid, luids) {
                proc.dedicated = Some(dedicated);
                proc.shared = Some(shared);
                proc.committed = Some(committed);
            }
        }
    }

    /// Processes with memory on the accepted adapters, in pid order.
    fn pids(&self, luids: &dyn Fn(&str) -> bool) -> Vec<u32> {
        let mut pids: Vec<u32> = self
            .by_pid_luid
            .keys()
            .filter(|(pid, luid)| *pid != 0 && luids(luid))
            .map(|(pid, _)| *pid)
            .collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }
}

fn held(proc: &GpuProc) -> u64 {
    proc.dedicated.unwrap_or(0) + proc.shared.unwrap_or(0)
}

/// The processes on the adapters `luids` accepts: load from `samples`, memory from `mem`, plus
/// processes that hold memory but have no load. Busiest first, then by memory, at most
/// [`MAX_PROCS`].
#[must_use]
pub fn procs_for(
    samples: &[EngineSample],
    luids: &dyn Fn(&str) -> bool,
    mem: &ProcMem,
) -> Vec<GpuProc> {
    let own: Vec<EngineSample> = samples.iter().filter(|s| luids(&s.luid)).cloned().collect();
    let mut out = calc::per_process(&own);
    mem.fill(&mut out, luids);
    let listed: HashSet<u32> = out.iter().map(|p| p.pid).collect();
    let mut idle: Vec<GpuProc> = mem
        .pids(luids)
        .into_iter()
        .filter(|pid| !listed.contains(pid))
        .map(|pid| GpuProc {
            pid,
            ..GpuProc::default()
        })
        .collect();
    mem.fill(&mut idle, luids);
    out.extend(idle.into_iter().filter(|p| held(p) >= MIN_IDLE_MEM));
    out.sort_by(|a, b| {
        b.total_pct
            .total_cmp(&a.total_pct)
            .then_with(|| held(b).cmp(&held(a)))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    out.truncate(MAX_PROCS);
    out
}

#[cfg(test)]
#[path = "gpu_split_tests.rs"]
mod tests;
