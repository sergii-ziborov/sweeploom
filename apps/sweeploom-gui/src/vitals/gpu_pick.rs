//! Which graphics adapter a tile reports, and how its memory reads. Pure, so tests cover it.

use std::collections::VecDeque;

use sweeploom_hostperf::{AdapterKind, GpuAdapter, MemPool};

use crate::format::format_bytes;

/// Samples that decide which adapter is the busy one.
const WINDOW: usize = 10;
/// Below this mean load every adapter counts as idle, percent.
const IDLE: f32 = 1.0;

fn mean_load(a: &GpuAdapter, line: Option<&VecDeque<f32>>) -> f32 {
    match line {
        Some(line) if !line.is_empty() => {
            let n = line.len().min(WINDOW);
            line.iter().rev().take(n).sum::<f32>() / n as f32
        }
        _ => a.total_pct,
    }
}

/// The adapter a tile reports: the only GPU; else the one with the highest mean load over its last
/// 10 samples; when all are idle, a discrete one first, then an integrated one. Software renderers
/// and the NPU are never picked, unless nothing else exists.
pub(crate) fn reported<'a>(
    adapters: &'a [GpuAdapter],
    line: &dyn Fn(&str) -> Option<&'a VecDeque<f32>>,
) -> Option<&'a GpuAdapter> {
    let real = |a: &&GpuAdapter| !matches!(a.kind, AdapterKind::Software | AdapterKind::Npu);
    let mut real_ones: Vec<&GpuAdapter> = adapters.iter().filter(real).collect();
    if real_ones.len() <= 1 {
        return real_ones.pop();
    }
    let loads: Vec<f32> = real_ones
        .iter()
        .map(|a| mean_load(a, line(&a.luid)))
        .collect();
    let best = loads.iter().copied().fold(0.0_f32, f32::max);
    if best >= IDLE {
        let at = loads.iter().position(|l| *l >= best)?;
        return real_ones.get(at).copied();
    }
    real_ones
        .iter()
        .find(|a| a.kind == AdapterKind::Discrete)
        .or_else(|| real_ones.iter().find(|a| a.kind == AdapterKind::Integrated))
        .or(real_ones.first())
        .copied()
}

/// Memory in use as "2.4 GB shared" or "1.2 GB VRAM".
pub(crate) fn mem_text(a: &GpuAdapter) -> String {
    let mem = a.memory();
    let word = match mem.pool {
        MemPool::Shared => "shared",
        MemPool::Dedicated => "VRAM",
    };
    format!("{} {word}", format_bytes(mem.used.unwrap_or(0)))
}

#[cfg(test)]
#[path = "gpu_pick_tests.rs"]
mod tests;
