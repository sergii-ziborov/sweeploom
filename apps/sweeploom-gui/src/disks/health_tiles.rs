//! Health tab: the tiles of a disk's card, from its NVMe log or its reliability counters. Owner: D3.

use sweeploom_disks::{Disk, DiskHealth, Media};

use crate::disks::view_state::{short_date, thousands};
use crate::theme::Tone;

/// One tile: a caption, a value and a second line.
pub(super) struct Tile {
    pub label: &'static str,
    pub value: String,
    pub sub: String,
    pub tone: Tone,
    pub tip: String,
}

const NEEDS_ADMIN: &str = "Needs admin: Analyze as admin";

fn tile(label: &'static str, value: impl Into<String>, sub: impl Into<String>, tone: Tone) -> Tile {
    Tile {
        label,
        value: value.into(),
        sub: sub.into(),
        tone,
        tip: String::new(),
    }
}

/// A tile for a counter only the helper reads: a dash until it has.
fn admin_tile(label: &'static str, value: Option<String>, sub: &str, tone: Tone) -> Tile {
    match value {
        Some(value) => tile(label, value, sub, tone),
        None => Tile {
            tip: NEEDS_ADMIN.to_owned(),
            ..tile(label, "\u{2014}", "", Tone::Muted)
        },
    }
}

fn temperature(health: &DiskHealth) -> Tile {
    let Some(now) = health.temperature_c else {
        return admin_tile("Temperature", None, "", Tone::Muted);
    };
    let tone = match (health.temperature_crit_c, health.temperature_warn_c) {
        (Some(crit), _) if now >= crit => Tone::Warn,
        (_, Some(warn)) if now >= warn => Tone::Caution,
        _ => Tone::Neutral,
    };
    let sub = health
        .temperature_crit_c
        .map(|crit| format!("crit {crit} \u{b0}C"))
        .unwrap_or_default();
    tile("Temperature", format!("{now} \u{b0}C"), sub, tone)
}

/// An NVMe disk: its own health log needs no admin.
pub(super) fn nvme_tiles(health: &DiskHealth) -> Vec<Tile> {
    let Some(n) = health.nvme.as_ref() else {
        return Vec::new();
    };
    let wear = if n.used_pct >= 90 {
        Tone::Caution
    } else {
        Tone::Neutral
    };
    let errors = if n.media_errors > 0 {
        Tone::Warn
    } else {
        Tone::Neutral
    };
    let hours = u64::try_from(n.power_on_hours).unwrap_or(u64::MAX);
    let written = (n.data_written_units * 512_000).min(u128::from(u64::MAX)) as u64;
    vec![
        temperature(health),
        tile(
            "Wear",
            format!("{} % used", n.used_pct),
            format!("spare {} %", n.spare_pct),
            wear,
        ),
        tile(
            "Power-on",
            format!("{} h", thousands(hours)),
            format!("{} days", hours / 24),
            Tone::Neutral,
        ),
        tile(
            "Written",
            crate::format::format_bytes(written),
            "since new",
            Tone::Neutral,
        ),
        tile(
            "Unsafe off",
            thousands(n.unsafe_shutdowns as u64),
            "power loss",
            Tone::Neutral,
        ),
        tile("Media errors", thousands(n.media_errors as u64), "", errors),
    ]
}

/// A SATA disk: the reliability counters need the admin helper.
pub(super) fn counters_tiles(health: &DiskHealth, disk: &Disk) -> Vec<Tile> {
    let c = health.counters.as_ref();
    let hours = c.and_then(|c| c.power_on_hours);
    let mut out = vec![
        temperature(health),
        admin_tile(
            "Power-on",
            hours.map(|h| format!("{} h", thousands(h))),
            "",
            Tone::Neutral,
        ),
    ];
    if disk.media == Media::Hdd {
        let cycles = c.and_then(|c| c.start_stop_cycles).map(u64::from);
        let value = cycles.map(thousands);
        out.push(admin_tile("Start/stop", value, "cycles", Tone::Neutral));
    } else {
        let wear = c.and_then(|c| c.wear_pct).map(|w| format!("{w} %"));
        out.push(admin_tile("Wear", wear, "", Tone::Neutral));
    }
    let uncorrected = c.and_then(|c| c.read_errors_uncorrected);
    let both = c.and_then(|c| Some((c.read_errors_corrected?, uncorrected?)));
    let tone = if uncorrected.unwrap_or(0) > 0 {
        Tone::Warn
    } else {
        Tone::Neutral
    };
    let value = both.map(|(a, b)| format!("{} / {}", thousands(a), thousands(b)));
    out.push(admin_tile("Read errors", value, "corrected / not", tone));
    out.push(fragmentation(health));
    out.push(optimized(health));
    out
}

fn fragmentation(health: &DiskHealth) -> Tile {
    let worst = health
        .optimize
        .iter()
        .filter_map(|(_, s)| Some((s.fragmentation_pct?, s.fragmented_files.unwrap_or(0))))
        .max_by_key(|(pct, _)| *pct);
    match worst {
        Some((pct, files)) => {
            let tone = if pct >= 30 {
                Tone::Caution
            } else {
                Tone::Neutral
            };
            let sub = format!("{} files", thousands(files));
            tile("Fragmentation", format!("{pct} %"), sub, tone)
        }
        None => tile("Fragmentation", "\u{2014}", "", Tone::Muted),
    }
}

fn optimized(health: &DiskHealth) -> Tile {
    let last = health
        .optimize
        .iter()
        .filter_map(|(_, s)| s.last_run_ms)
        .max();
    match last {
        Some(ms) => tile("Last optimized", short_date(ms), "", Tone::Neutral),
        None => tile("Last optimized", "never", "", Tone::Muted),
    }
}

/// The tiles a disk gets: its NVMe log when it has one, else its counters.
pub(super) fn tiles_for(health: &DiskHealth, disk: &Disk) -> Vec<Tile> {
    if health.nvme.is_some() {
        nvme_tiles(health)
    } else {
        counters_tiles(health, disk)
    }
}
