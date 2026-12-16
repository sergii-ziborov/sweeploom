//! The header of the GPU modal and the problem counts after its tab labels. The header names the
//! adapter the modal reports (see `gpu_pick::reported`); on the NPU tab it is the NPU's.

use sweeploom_hostperf::{GpuAdapter, GpuNow};

use super::Tab;
use super::bodies::Head;
use super::gpu::gpu;
use super::gpu_devices;
use super::gpu_pick::{mem_text, reported};
use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::theme::Tone;
/// The adapter the header and the Memory figure speak of (see `gpu_pick::reported`).
pub(super) fn picked<'a>(app: &'a SweepLoomApp, g: &'a GpuNow) -> Option<&'a GpuAdapter> {
    reported(&g.adapters, &|luid| app.vitals.gpu_line(luid))
}

/// The engine type with the most load on one adapter, or "idle".
fn busiest(a: &GpuAdapter) -> &str {
    a.engines
        .iter()
        .max_by(|x, y| x.pct.total_cmp(&y.pct))
        .map_or("idle", |e| e.kind.as_str())
}

/// Problems after the Overview label (all devices) and the NPU label (the NPU alone).
pub(super) fn issue_count(app: &SweepLoomApp, tab: Tab) -> usize {
    let Some(g) = app.vitals.latest().and_then(|n| n.reading.gpu.as_ref()) else {
        return 0;
    };
    if tab == Tab::Npu {
        let npu = g
            .npu
            .as_ref()
            .map(|a| gpu_devices::Device { a, offline: false });
        return npu.map_or(0, |d| gpu_devices::issues_of(app, &d).len());
    }
    gpu_devices::issue_count(app, g)
}

/// The header of the NPU tab: its name, memory and driver, and its own load.
fn npu_head(g: &GpuNow) -> Head {
    let (subtitle, value) = g.npu.as_ref().map_or_else(
        || ("no NPU reading yet".to_owned(), "\u{2014}".to_owned()),
        |n| {
            (
                format!(
                    "{} \u{b7} {} \u{b7} {}",
                    n.short_name(),
                    mem_text(n),
                    gpu_devices::driver_text(&n.driver)
                ),
                format!("{:.0} %", n.total_pct),
            )
        },
    );
    Head {
        glyph: Glyph::Tab(crate::icons::TabGlyph::Model),
        subtitle,
        value,
        tone: Tone::Neutral,
    }
}

pub(super) fn head(app: &SweepLoomApp) -> Head {
    let g = gpu(app);
    if let (Some(g), Some((_, Tab::Npu))) = (&g, app.vitals.current()) {
        return npu_head(g);
    }
    let subtitle = g.as_ref().map_or_else(String::new, |g| {
        let others = gpu_devices::devices(g).len().saturating_sub(1);
        let more = if others > 0 {
            format!(" \u{b7} +{others} more")
        } else {
            String::new()
        };
        picked(app, g).map_or_else(
            || "no graphics adapter running".to_owned(),
            |a| {
                format!(
                    "{} \u{b7} {} \u{b7} {}{more}",
                    busiest(a),
                    mem_text(a),
                    a.short_name()
                )
            },
        )
    });
    Head {
        glyph: Glyph::Tab(crate::icons::TabGlyph::Model),
        subtitle,
        value: g.map_or("—".into(), |g| format!("{:.0} %", g.total_pct)),
        tone: Tone::Neutral,
    }
}
