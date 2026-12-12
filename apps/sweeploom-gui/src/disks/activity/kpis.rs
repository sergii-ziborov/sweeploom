//! The KPI row: Read, Write, Busy, Response, Queue and Temperature as mini tiles with sparklines.
//!
//! The value is the newest reading in Live and the mean over the range otherwise; the line under it
//! names the peak. What a tier cannot fit moves into a tooltip, as on the other fitted pages.

use eframe::egui::{self, Align2, CornerRadius, FontId, Sense, StrokeKind, vec2};

use super::series::{Kpis, Range, Stat};
use crate::format::format_bytes;
use crate::theme::{self, Tone};
use crate::widgets::{self, fit::Tier};

/// Height of the row per tier.
pub(super) const fn height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 76.0,
        Tier::Compact => 64.0,
        Tier::Tight => 56.0,
    }
}

/// One mini tile.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tile {
    /// "Read", "Write", ...
    pub label: &'static str,
    /// The big value, or "—".
    pub value: String,
    /// The line under it.
    pub sub: String,
    /// Value color.
    pub tone: Tone,
    /// The spark, oldest first.
    pub spark: Vec<f32>,
    /// The tooltip: what the number means, and what moved here.
    pub tip: String,
}

/// The temperature tile's facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Temp {
    /// Hottest picked disk's reading.
    pub now: Option<i16>,
    /// That disk's name, shown when several disks are picked.
    pub disk: String,
    /// Warning threshold.
    pub warn: Option<i16>,
    /// Critical threshold.
    pub crit: Option<i16>,
    /// Temperature points of the range.
    pub spark: Vec<f32>,
}

/// "412 MB/s".
pub(super) fn rate(bps: f64) -> String {
    format!("{}/s", format_bytes(bps.max(0.0) as u64))
}

fn missing(mac: bool) -> String {
    if mac {
        "macOS does not report this without an administrator password".to_owned()
    } else {
        "Not reported for this disk".to_owned()
    }
}

fn tile(
    label: &'static str,
    stat: &Stat,
    show: impl Fn(f64) -> String,
    tip: &str,
    mac: bool,
) -> Tile {
    let (value, sub, tip) = match stat.value {
        Some(v) => (
            show(v),
            stat.peak
                .map_or_else(String::new, |p| format!("peak {}", show(p))),
            tip.to_owned(),
        ),
        None => ("\u{2014}".to_owned(), String::new(), missing(mac)),
    };
    Tile {
        label,
        value,
        sub,
        tone: Tone::Neutral,
        spark: stat.spark.clone(),
        tip,
    }
}

/// The tiles for `tier` and `width`. `store` is the Mac App Store edition (no busy or response);
/// `mac` words the tooltip of a value that is missing.
pub(super) fn tiles(
    k: &Kpis,
    temp: &Temp,
    range: Range,
    tier: Tier,
    width: f32,
    (store, mac): (bool, bool),
) -> Vec<Tile> {
    let when = if range == Range::Live {
        "now"
    } else {
        "average"
    };
    let busy_tip = "Share of the time a request was in flight. 100 % means always busy, not \
necessarily slow.";
    let mut out = vec![
        tile(
            "Read",
            &k.read,
            rate,
            &format!("Bytes read per second, {when}."),
            mac,
        ),
        tile(
            "Write",
            &k.write,
            rate,
            &format!("Bytes written per second, {when}."),
            mac,
        ),
    ];
    let mut busy = tile("Busy", &k.busy, |v| format!("{v:.0} %"), busy_tip, mac);
    let resp = tile(
        "Response",
        &k.resp,
        |v| format!("{v:.1} ms"),
        "Average time a request took.",
        mac,
    );
    let queue = tile(
        "Queue",
        &k.queue,
        |v| format!("{v:.1}"),
        "Average requests waiting.",
        mac,
    );
    let temperature = temp_tile(temp, mac);
    let fold = |busy: &mut Tile, extra: &[&Tile]| {
        for t in extra {
            busy.tip = format!("{}\n{}: {}", busy.tip, t.label, t.value);
        }
    };
    if tier == Tier::Tight {
        fold(&mut busy, &[&queue, &temperature]);
    } else if width < 900.0 && tier == Tier::Compact {
        fold(&mut busy, &[&queue]);
    }
    if !store {
        out.push(busy);
        out.push(resp);
    }
    if tier != Tier::Tight && !(width < 900.0 && tier == Tier::Compact) && !store {
        out.push(queue);
    }
    if tier != Tier::Tight {
        out.push(temperature);
    }
    out
}

fn temp_tile(t: &Temp, mac: bool) -> Tile {
    let tone = match (t.now, t.warn, t.crit) {
        (Some(now), _, Some(crit)) if now >= crit => Tone::Warn,
        (Some(now), Some(warn), _) if now >= warn => Tone::Caution,
        _ => Tone::Neutral,
    };
    Tile {
        label: "Temp",
        value: t
            .now
            .map_or_else(|| "\u{2014}".to_owned(), |c| format!("{c} \u{b0}C")),
        sub: if t.now.is_some() {
            t.disk.clone()
        } else {
            String::new()
        },
        tone,
        spark: t.spark.clone(),
        tip: if t.now.is_some() {
            "The hottest disk's last reading.".to_owned()
        } else {
            missing(mac)
        },
    }
}

/// Draw the tiles side by side across the row.
pub(super) fn draw(ui: &mut egui::Ui, tiles: &[Tile], tier: Tier) {
    let gap = 8.0;
    let n = tiles.len().max(1) as f32;
    let width = ((ui.available_width() - gap * (n - 1.0)) / n).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, tile) in tiles.iter().enumerate() {
            draw_tile(ui, tile, vec2(width, height(tier)), tier, index);
        }
    });
}

fn draw_tile(ui: &mut egui::Ui, tile: &Tile, size: egui::Vec2, tier: Tier, index: usize) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::card_fill(ui),
        theme::card_stroke(ui),
        StrokeKind::Inside,
    );
    let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
    let left = rect.left() + 10.0;
    let big = if tier == Tier::Roomy { 20.0 } else { 18.0 };
    painter.text(
        egui::pos2(left, rect.top() + 7.0),
        Align2::LEFT_TOP,
        tile.label,
        FontId::proportional(11.5),
        theme::muted(ui),
    );
    painter.text(
        egui::pos2(left, rect.top() + 21.0),
        Align2::LEFT_TOP,
        &tile.value,
        FontId::proportional(big),
        theme::tone(ui, tile.tone),
    );
    if tier != Tier::Tight {
        painter.text(
            egui::pos2(left, rect.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            &tile.sub,
            FontId::proportional(11.5),
            theme::muted(ui),
        );
    }
    let spark_w = (rect.width() * 0.34).min(64.0);
    if spark_w >= 32.0 && tile.spark.len() >= 2 {
        let area = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 10.0 - spark_w, rect.top() + 10.0),
            vec2(spark_w, 24.0),
        );
        let top = tile.spark.iter().copied().fold(0.0_f32, f32::max);
        widgets::paint_series(ui, area, &tile.spark, 0.0, top, theme::series(ui, index));
    }
    response.on_hover_text(&tile.tip);
}

#[cfg(test)]
#[path = "kpis_tests.rs"]
mod tests;
