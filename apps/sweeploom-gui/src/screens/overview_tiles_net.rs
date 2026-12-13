//! The Network and GPU tiles of the Overview.

use super::{metric, tile};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::icons::Glyph;
use crate::widgets::{Metric, TileViz, Tone};

pub(super) fn network_card(app: &SweepLoomApp) -> Metric {
    if app.rewind.is_rewound() {
        let host = crate::rewind::host_at(app);
        let trend = crate::rewind::tail(app).map_or_else(Vec::new, |tail| tail.net.clone());
        let up = host.tx_bps.map_or_else(
            || "Upload not recorded".into(),
            |bps| format!("up {}/s", format_bytes(bps as u64)),
        );
        return historical(
            Glyph::Network,
            "Network down",
            host.rx_bps
                .map(|bps| format!("{}/s", format_bytes(bps as u64))),
            up,
            trend,
            None,
        );
    }
    let (value, sub, spark) = app.vitals.latest().map_or_else(
        || ("—".to_owned(), "measuring…".to_owned(), Vec::new()),
        |n| {
            let kind = n
                .reading
                .net
                .iter()
                .max_by_key(|i| i.rx + i.tx)
                .map_or("no link", |i| crate::vitals::network::kind_word(i.kind));
            (
                format!("{}/s", format_bytes(n.rx_bps as u64)),
                format!("up {}/s · {kind}", format_bytes(n.tx_bps as u64)),
                n.net_spark.clone(),
            )
        },
    );
    metric(tile(
        Glyph::Network,
        "Network down",
        value,
        sub,
        Tone::Neutral,
        TileViz::Trend(spark, None),
    ))
}

pub(super) fn gpu_card(app: &SweepLoomApp) -> Metric {
    if app.rewind.is_rewound() {
        let host = crate::rewind::host_at(app);
        let trend = crate::rewind::tail(app).map_or_else(Vec::new, |tail| tail.gpu.clone());
        return historical(
            Glyph::Tab(crate::icons::TabGlyph::Model),
            "GPU",
            host.gpu_pct.map(|pct| format!("{pct:.0}%")),
            "GPU load".into(),
            trend,
            Some(100.0),
        );
    }
    let (value, sub, spark) = app
        .vitals
        .latest()
        .and_then(|n| n.reading.gpu.as_ref().map(|g| (n, g)))
        .map_or_else(
            || ("—".to_owned(), "measuring…".to_owned(), Vec::new()),
            |(n, g)| {
                let top = g
                    .engines
                    .iter()
                    .max_by(|a, b| a.pct.total_cmp(&b.pct))
                    .map_or("idle", |e| e.kind.as_str());
                let used: u64 = g.adapters.iter().filter_map(|a| a.dedicated_used).sum();
                let total = g.adapters.iter().filter_map(|a| a.dedicated_total).max();
                let mem = total.map_or_else(
                    || format_bytes(used),
                    |t| format!("{} of {}", format_bytes(used), format_bytes(t)),
                );
                (
                    format!("{:.0}%", g.total_pct),
                    format!("{top} · {mem}"),
                    n.gpu_spark.clone(),
                )
            },
        );
    metric(tile(
        Glyph::Tab(crate::icons::TabGlyph::Model),
        "GPU",
        value,
        sub,
        Tone::Neutral,
        TileViz::Trend(spark, Some(100.0)),
    ))
}

fn historical(
    icon: Glyph,
    label: &str,
    value: Option<String>,
    sub: String,
    trend: Vec<f32>,
    top: Option<f32>,
) -> Metric {
    let (value, sub) =
        value.map_or_else(|| ("—".into(), "Not recorded".into()), |value| (value, sub));
    metric(tile(
        icon,
        label,
        value,
        sub,
        Tone::Neutral,
        TileViz::Trend(trend, top),
    ))
}
