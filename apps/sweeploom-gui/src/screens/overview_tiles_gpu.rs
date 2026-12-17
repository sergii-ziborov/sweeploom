//! The GPU and NPU tiles of the Overview. The GPU tile names the adapter it reports (see
//! `vitals::gpu_pick`); the NPU tile exists only on a machine that has one.

use sweeploom_hostperf::GpuAdapter;

use super::net::historical;
use super::{metric, tile};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::icons::{Glyph, TabGlyph};
use crate::vitals::gpu_pick::{mem_text, reported};
use crate::vitals::gpu_tone;
use crate::widgets::{Metric, StatTile, TileViz, Tone};

fn top_engine(a: &GpuAdapter) -> &str {
    a.engines
        .iter()
        .max_by(|x, y| x.pct.total_cmp(&y.pct))
        .map_or("idle", |e| e.kind.as_str())
}

pub(super) fn gpu_card(app: &SweepLoomApp) -> Metric {
    if app.rewind.is_rewound() {
        let host = crate::rewind::host_at(app);
        let trend = crate::rewind::tail(app).map_or_else(Vec::new, |tail| tail.gpu.clone());
        return historical(
            Glyph::Tab(TabGlyph::Model),
            "GPU",
            host.gpu_pct.map(|pct| format!("{pct:.0}%")),
            "GPU load".into(),
            trend,
            Some(100.0),
        );
    }
    let live = app
        .vitals
        .latest()
        .and_then(|n| n.reading.gpu.as_ref().map(|g| (n, g)));
    let Some((now, g)) = live else {
        return metric(tile(
            Glyph::Tab(TabGlyph::Model),
            "GPU",
            "\u{2014}".into(),
            "measuring\u{2026}".into(),
            Tone::Neutral,
            TileViz::Trend(Vec::new(), Some(100.0)),
        ));
    };
    let picked = reported(&g.adapters, &|luid| app.vitals.gpu_line(luid));
    let (label, value, sub, spark) = picked.map_or_else(
        || {
            let top = g.engines.iter().max_by(|x, y| x.pct.total_cmp(&y.pct));
            let sub = top.map_or("idle", |e| e.kind.as_str()).to_owned();
            ("GPU".to_owned(), g.total_pct, sub, now.gpu_spark.clone())
        },
        |a| {
            let spark = app.vitals.gpu_line(&a.luid).map_or_else(
                || now.gpu_spark.clone(),
                |line| line.iter().copied().collect(),
            );
            let sub = format!("{} \u{b7} {}", top_engine(a), mem_text(a));
            (a.short_name(), a.total_pct, sub, spark)
        },
    );
    metric(tile(
        Glyph::Tab(TabGlyph::Model),
        &label,
        format!("{value:.0}%"),
        sub,
        gpu_tone::tone(&gpu_tone::lines(app, g, false)),
        TileViz::Trend(spark, Some(100.0)),
    ))
}

/// The name of the process that uses the NPU most, from the latest process snapshot.
fn busiest_name(app: &SweepLoomApp, npu: &GpuAdapter) -> Option<String> {
    let busiest = npu
        .procs
        .iter()
        .filter(|p| p.total_pct > 0.0)
        .max_by(|a, b| a.total_pct.total_cmp(&b.total_pct))?;
    let snapshot = app.snapshot.as_ref()?;
    snapshot
        .processes
        .iter()
        .find(|p| p.pid == busiest.pid)
        .map(|p| p.name.clone())
}

/// The NPU tile when there is no NPU reading: its problem when Windows lists it as not working,
/// "Not reporting" when the counters have stopped listing it, "measuring..." before any reading.
fn missing_npu(app: &SweepLoomApp, icon: Glyph, label: &str) -> StatTile {
    let gpu = app.vitals.latest().and_then(|n| n.reading.gpu.as_ref());
    let (sub, tone) = match gpu {
        None => ("measuring\u{2026}".to_owned(), Tone::Neutral),
        Some(g) => gpu_tone::offline_npu_line(app, g).map_or_else(
            || ("Not reporting".to_owned(), Tone::Neutral),
            |l| (l.text, Tone::Warn),
        ),
    };
    tile(
        icon,
        label,
        "\u{2014}".into(),
        sub,
        tone,
        TileViz::Trend(Vec::new(), Some(100.0)),
    )
}

pub(super) fn npu_card(app: &SweepLoomApp) -> Metric {
    let icon = Glyph::Tab(TabGlyph::Model);
    let npu = app
        .vitals
        .latest()
        .and_then(|n| n.reading.gpu.as_ref())
        .and_then(|g| g.npu.as_ref());
    let label = npu.map_or_else(|| "NPU".to_owned(), GpuAdapter::short_name);
    if app.rewind.is_rewound() {
        // The NPU is not recorded in history.
        return historical(icon, &label, None, String::new(), Vec::new(), Some(100.0));
    }
    let Some(npu) = npu else {
        return metric(missing_npu(app, icon, &label));
    };
    let gpu = app.vitals.latest().and_then(|n| n.reading.gpu.as_ref());
    let lines = gpu.map_or_else(Vec::new, |g| gpu_tone::lines(app, g, true));
    let who = busiest_name(app, npu).unwrap_or_else(|| "idle".into());
    let used = npu.memory().used.unwrap_or(0);
    let spark = app
        .vitals
        .npu_line()
        .map_or_else(Vec::new, |line| line.iter().copied().collect());
    metric(tile(
        icon,
        &label,
        format!("{:.0}%", npu.total_pct),
        format!("{who} \u{b7} {}", format_bytes(used)),
        gpu_tone::tone(&lines),
        TileViz::Trend(spark, Some(100.0)),
    ))
}
