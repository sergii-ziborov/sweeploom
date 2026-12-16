//! The GPU part of folding one reading in: the total spark, the engine lines, one line per
//! graphics adapter and the NPU line. Every line keeps its last 60 points.

use std::collections::VecDeque;

use sweeploom_hostperf::GpuNow;

use super::HostNow;
use super::sampler::{Extra, SPARK, push_spark};

fn push(line: &mut VecDeque<f32>, value: f32) {
    line.push_back(value);
    while line.len() > SPARK {
        line.pop_front();
    }
}

/// Fold one GPU reading into the tile spark and the lines the modal draws. `total_pct` and the
/// adapter lines leave the NPU out; it has its own line.
pub(crate) fn fold(extra: &mut Extra, now: &mut HostNow, gpu: &GpuNow) {
    push_spark(&mut now.gpu_spark, gpu.total_pct);
    for engine in &gpu.engines {
        push(
            extra.engines.entry(engine.kind.clone()).or_default(),
            engine.pct,
        );
    }
    extra
        .adapters
        .retain(|luid, _| gpu.adapters.iter().any(|a| &a.luid == luid));
    for adapter in &gpu.adapters {
        push(
            extra.adapters.entry(adapter.luid.clone()).or_default(),
            adapter.total_pct,
        );
    }
    match &gpu.npu {
        Some(npu) => push(&mut extra.npu, npu.total_pct),
        None => extra.npu.clear(),
    }
}
