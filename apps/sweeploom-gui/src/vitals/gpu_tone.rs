//! The tone of the Overview's GPU and NPU tiles, from the same problem lines the modal shows, so
//! an old driver reset (a note in the modal) does not colour the tile.

use sweeploom_hostperf::{AdapterKind, GpuNow};

use super::gpu_devices::{devices, issues_of};
use super::gpu_issues::{self, IssueLine};
use crate::app::SweepLoomApp;
use crate::theme::Tone;

/// Problem lines of the NPU (`npu`) or of every other device (`!npu`): running or not.
pub(crate) fn lines(app: &SweepLoomApp, g: &GpuNow, npu: bool) -> Vec<IssueLine> {
    devices(g)
        .iter()
        .filter(|d| (d.a.kind == AdapterKind::Npu) == npu)
        .flat_map(|d| issues_of(app, d))
        .collect()
}

/// The first problem line of an NPU that Windows lists but does not run.
pub(crate) fn offline_npu_line(app: &SweepLoomApp, g: &GpuNow) -> Option<IssueLine> {
    let list = devices(g);
    let d = list
        .iter()
        .find(|d| d.offline && d.a.kind == AdapterKind::Npu)?;
    issues_of(app, d).into_iter().next()
}

/// A tile is Warn for a real problem, Caution for a warning, and plain for notes and nothing.
pub(crate) fn tone(lines: &[IssueLine]) -> Tone {
    match gpu_issues::worst(lines) {
        Some(Tone::Warn) => Tone::Warn,
        Some(Tone::Caution) => Tone::Caution,
        _ => Tone::Neutral,
    }
}

#[cfg(test)]
#[path = "gpu_tone_tests.rs"]
mod tests;
