//! Overview KPI tiles: memory, CPU, disk, network, idle sessions and GPU. Each opens its metric
//! modal; only the App Store edition's Folder access tile still links out.

use sweeploom_core::Recommendation;
use sweeploom_hostperf::Pressure;

use super::Pick;
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::icons::Glyph;
use crate::nav::{Dest, Nav};
use crate::vitals::{Focus, Vital};
use crate::widgets::{Metric, StatTile, TileViz, Tone, cpu_cores};
use net::{gpu_card, network_card};

#[path = "overview_tiles_net.rs"]
mod net;

pub(super) fn tile(
    icon: Glyph,
    label: &str,
    value: String,
    sub: String,
    tone: Tone,
    viz: TileViz,
) -> StatTile {
    StatTile {
        icon: Some(icon),
        label: label.into(),
        value,
        sub,
        tone,
        viz,
    }
}

pub(super) fn metric(tile: StatTile) -> Metric {
    // The row reports the index; `Pick` says what it opens.
    Metric {
        tile,
        open: Dest::Screen(Nav::Overview),
    }
}

fn modal(vital: Vital) -> Pick {
    Pick::Vital(vital, None, Focus::None)
}

/// Tiles in order, each with what a click opens.
pub(super) fn overview_cards(
    app: &SweepLoomApp,
    cores: &cpu_cores::CoreHistory,
) -> Vec<(Metric, Pick)> {
    let mut out = vec![
        (memory_card(app), modal(Vital::Memory)),
        (cpu_card(app, cores), modal(Vital::Cpu)),
    ];
    if crate::edition::STORE {
        let card = access_card(app);
        let pick = Pick::Dest(card.open);
        out.push((card, pick));
    }
    out.push((disk_card(app), modal(Vital::Disk)));
    out.push((network_card(app), modal(Vital::Network)));
    if !crate::edition::STORE {
        out.push((idle_card(app), modal(Vital::Idle)));
        if app.vitals.gpu_present() {
            out.push((gpu_card(app), modal(Vital::Gpu)));
        }
    }
    out
}

/// App Store edition: how many folders SweepLoom may read.
fn access_card(app: &SweepLoomApp) -> Metric {
    let count = app.folder_access.active().len();
    let (value, sub, tone) = if count == 0 {
        (
            "None".into(),
            "grant folders to start".into(),
            Tone::Caution,
        )
    } else {
        (count.to_string(), "folders granted".into(), Tone::Ok)
    };
    Metric {
        tile: tile(
            Glyph::Explorer,
            "Folder access",
            value,
            sub,
            tone,
            TileViz::None,
        ),
        open: Dest::Screen(Nav::Settings),
    }
}

fn memory_card(app: &SweepLoomApp) -> Metric {
    let memory = app
        .snapshot
        .as_ref()
        .map(|item| item.memory)
        .unwrap_or_default();
    let mem_total = memory.total_bytes.max(1);
    let mem_avail = memory
        .available_bytes
        .max(memory.total_bytes.saturating_sub(memory.used_bytes));
    let mem_used = 1.0 - (mem_avail as f32 / mem_total as f32);
    let pressure = app
        .vitals
        .latest()
        .map_or(Pressure::Unknown, |n| n.reading.mem.pressure);
    let tone = match pressure {
        Pressure::High => Tone::Warn,
        Pressure::Elevated => Tone::Caution,
        _ if mem_used >= 0.9 => Tone::Warn,
        _ => Tone::Neutral,
    };
    let sub = format!(
        "{:.0}% of {} in use",
        mem_used * 100.0,
        format_bytes(memory.total_bytes)
    );
    let sub = match pressure {
        Pressure::High => format!("{sub} · pressure high"),
        Pressure::Elevated => format!("{sub} · pressure elevated"),
        _ => sub,
    };
    metric(tile(
        Glyph::Memory,
        "Memory available",
        format_bytes(mem_avail),
        sub,
        tone,
        TileViz::Meter(mem_used.clamp(0.0, 1.0)),
    ))
}

fn idle(app: &SweepLoomApp) -> impl Iterator<Item = &sweeploom_core::LiveSession> + Clone {
    app.sessions
        .iter()
        .filter(|session| session.recommendation.recommendation != Recommendation::Keep)
}

fn cpu_card(app: &SweepLoomApp, cores: &cpu_cores::CoreHistory) -> Metric {
    let cpu = app
        .snapshot
        .as_ref()
        .map(|item| item.cpu.usage_percent)
        .unwrap_or(0.0);
    let tracked = app
        .sessions
        .iter()
        .map(|session| session.cpu_percent.max(0.0))
        .sum::<f32>();
    let sessions = crate::format::cpu_percent_label(tracked, cores.cores.len());
    let sub = if crate::edition::STORE {
        cores.summary()
    } else {
        format!("{} · sessions {sessions}", cores.summary())
    };
    let tone = if cpu >= 85.0 {
        Tone::Warn
    } else {
        Tone::Neutral
    };
    metric(tile(
        Glyph::Cpu,
        "CPU load",
        format!("{cpu:.0}%"),
        sub,
        tone,
        TileViz::Trend(cores.total.iter().copied().collect(), Some(100.0)),
    ))
}

fn idle_card(app: &SweepLoomApp) -> Metric {
    let stale = idle(app)
        .filter(|session| {
            matches!(
                session.recommendation.recommendation,
                Recommendation::Recommended | Recommendation::StronglyRecommended
            )
        })
        .count();
    let reclaimable = idle(app)
        .map(|session| session.recommendation.estimated_reclaimable_rss)
        .sum::<u64>();
    let (value, sub, tone) = if stale == 0 {
        ("None".into(), "nothing idle yet".into(), Tone::Ok)
    } else {
        (
            format_bytes(reclaimable),
            format!("{stale} idle to review"),
            Tone::Caution,
        )
    };
    metric(tile(
        Glyph::Sessions,
        "Idle sessions",
        value,
        sub,
        tone,
        TileViz::None,
    ))
}

fn disk_card(app: &SweepLoomApp) -> Metric {
    let review = crate::screens::review_bytes(app);
    let output = review.map_or_else(
        || "open Cleanup to measure".to_owned(),
        |(bytes, complete)| {
            if bytes == 0 {
                return "no project output to reclaim".to_owned();
            }
            format!(
                "{} in project output",
                crate::format::format_bytes_bound(bytes, complete)
            )
        },
    );
    let (value, fill, tone, sub) = match crate::vitals::disk::home_volume(app) {
        Some((mount, total, avail)) => (
            format_bytes(*avail),
            1.0 - (*avail as f32 / (*total).max(1) as f32),
            if *avail < 8 * 1024 * 1024 * 1024 {
                Tone::Warn
            } else {
                Tone::Neutral
            },
            format!("{} · {output}", crate::format::short_path(mount)),
        ),
        None => ("—".to_owned(), 0.0, Tone::Neutral, output),
    };
    metric(StatTile {
        icon: Some(Glyph::Volume),
        label: "Disk free".into(),
        value,
        sub,
        tone,
        viz: TileViz::Meter(fill.clamp(0.0, 1.0)),
    })
}
