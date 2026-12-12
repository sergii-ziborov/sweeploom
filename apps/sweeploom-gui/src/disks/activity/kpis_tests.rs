//! Which tiles each tier shows, what moves into tooltips, and the words of a missing value.

use super::super::series::{Row, kpis as compute};
use super::*;

fn stats() -> Kpis {
    let rows: Vec<Row> = (0..5)
        .map(|i| Row {
            at: 1_000 + i,
            secs: 1,
            read_bps: 12.4e6,
            write_bps: 3.1e6,
            busy: Some(18.0),
            resp_ms: Some(0.4),
            queue: Some(0.2),
        })
        .collect();
    compute(&rows, Range::Live)
}

fn temp() -> Temp {
    Temp {
        now: Some(41),
        disk: "Disk 0".into(),
        warn: Some(70),
        crit: Some(88),
        spark: vec![40.0, 41.0],
    }
}

fn labels(tiles: &[Tile]) -> Vec<&'static str> {
    tiles.iter().map(|t| t.label).collect()
}

#[test]
fn roomy_shows_six_tiles_with_values_and_peaks() {
    let tiles = tiles(
        &stats(),
        &temp(),
        Range::Live,
        Tier::Roomy,
        1100.0,
        (false, false),
    );
    assert_eq!(
        labels(&tiles),
        ["Read", "Write", "Busy", "Response", "Queue", "Temp"]
    );
    assert_eq!(tiles[2].value, "18 %");
    assert_eq!(tiles[3].value, "0.4 ms");
    assert_eq!(tiles[4].value, "0.2");
    assert_eq!(tiles[5].value, "41 \u{b0}C");
    assert!(
        tiles[0].value.ends_with("/s") && tiles[0].sub.starts_with("peak "),
        "{:?}",
        tiles[0]
    );
    assert_eq!(tiles[5].sub, "Disk 0");
    assert!(
        tiles[2].tip.contains("100 % means always busy"),
        "{}",
        tiles[2].tip
    );
}

#[test]
fn compact_drops_queue_below_900_and_tight_keeps_four_tiles_with_the_rest_in_busys_tooltip() {
    let k = stats();
    let wide = tiles(
        &k,
        &temp(),
        Range::Day,
        Tier::Compact,
        1000.0,
        (false, false),
    );
    assert_eq!(wide.len(), 6);
    let narrow = tiles(
        &k,
        &temp(),
        Range::Day,
        Tier::Compact,
        880.0,
        (false, false),
    );
    assert_eq!(
        labels(&narrow),
        ["Read", "Write", "Busy", "Response", "Temp"]
    );
    assert!(narrow[2].tip.contains("Queue: 0.2"), "{}", narrow[2].tip);
    let tight = tiles(&k, &temp(), Range::Live, Tier::Tight, 620.0, (false, false));
    assert_eq!(labels(&tight), ["Read", "Write", "Busy", "Response"]);
    assert!(
        tight[2].tip.contains("Queue: 0.2") && tight[2].tip.contains("Temp: 41"),
        "{}",
        tight[2].tip
    );
    assert_eq!(height(Tier::Roomy), 76.0);
    assert_eq!((height(Tier::Compact), height(Tier::Tight)), (64.0, 56.0));
}

#[test]
fn the_store_edition_has_no_busy_or_response() {
    let store = tiles(
        &stats(),
        &temp(),
        Range::Live,
        Tier::Roomy,
        1100.0,
        (true, true),
    );
    assert_eq!(labels(&store), ["Read", "Write", "Temp"]);
}

#[test]
fn a_missing_value_is_a_dash_with_the_platforms_words() {
    let none = compute(&[], Range::Live);
    let off = Temp::default();
    let plain = tiles(
        &none,
        &off,
        Range::Live,
        Tier::Roomy,
        1100.0,
        (false, false),
    );
    assert!(plain.iter().all(|t| t.value == "\u{2014}"));
    assert_eq!(plain[2].tip, "Not reported for this disk");
    let mac = tiles(&none, &off, Range::Live, Tier::Roomy, 1100.0, (false, true));
    assert_eq!(
        mac[2].tip,
        "macOS does not report this without an administrator password"
    );
}

#[test]
fn the_temperature_turns_caution_at_the_warning_and_warn_at_the_critical_threshold() {
    let mut t = temp();
    assert_eq!(temp_tile(&t, false).tone, Tone::Neutral);
    t.now = Some(70);
    assert_eq!(temp_tile(&t, false).tone, Tone::Caution);
    t.now = Some(88);
    assert_eq!(temp_tile(&t, false).tone, Tone::Warn);
    t.now = None;
    assert_eq!(temp_tile(&t, false).value, "\u{2014}");
}
