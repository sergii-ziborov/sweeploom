//! The heatmap's grids: coverage rules, the scale, the typical week, the current hour, the tooltip.

use eframe::egui::{Rect, pos2, vec2};
use sweeploom_disks::activity::NO_TEMP;
use sweeploom_disks::activity::fake::fake_history;

use super::super::heat::{cell_at, tooltip};
use super::super::series::Info;
use super::*;

const NOW: u32 = 1_796_904_000; // Thu 10 Dec 2026, 12:00 UTC
const HOUR: u32 = 3600;

fn fake() -> Vec<Rings> {
    fake_history()
        .into_iter()
        .map(|(key, t)| Rings::from_tiered(key, Info::default(), &t))
        .collect()
}

fn hour_point(at: u32, secs: u16, bytes: u64) -> DiskPoint {
    DiskPoint {
        at,
        secs,
        read: bytes,
        busy_permille: 500,
        busy_max_permille: 500,
        resp_us: 600,
        requests: 100,
        temp_c: NO_TEMP,
        ..DiskPoint::default()
    }
}

fn hours(points: &[DiskPoint]) -> Rings {
    let mut r = Rings::new("d".into(), Info::default());
    points.iter().for_each(|p| r.hour.push(*p));
    r
}

fn col_of_max(grid: &Grid) -> usize {
    let mut best = (0.0, 0);
    for row in 0..ROWS {
        for col in 0..COLS {
            if let Some(cell) = grid.at(row, col)
                && cell.bytes() > best.0
            {
                best = (cell.bytes(), col);
            }
        }
    }
    best.1
}

#[test]
fn the_last_seven_days_have_real_dates_newest_at_the_bottom() {
    let all = fake();
    let picked: Vec<&Rings> = all.iter().collect();
    let grid = last7(&picked, NOW, 0);
    assert_eq!(
        grid.labels,
        [
            "Fri 4", "Sat 5", "Sun 6", "Mon 7", "Tue 8", "Wed 9", "Thu 10"
        ]
    );
    assert_eq!(grid.cells.len(), ROWS * COLS);
    assert_eq!(grid.current, Some((6, 12)), "Thursday, the hour 12:00");
    assert!(
        grid.at(6, 12).is_none(),
        "the current hour has no record yet"
    );
    assert!(grid.at(6, 11).is_some() && grid.at(0, 0).is_some());
    assert!(grid.at(6, 13).is_none(), "the future is blank");
}

#[test]
fn the_backup_at_two_on_disk_one_is_the_darkest_cell() {
    let all = fake();
    let backup_disk = [&all[1]];
    assert_eq!(col_of_max(&last7(&backup_disk, NOW, 0)), 2);
    let both: Vec<&Rings> = all.iter().collect();
    assert_eq!(col_of_max(&last7(&both, NOW, 0)), 2);
    // Disk 0 alone: the working hours, 10 to 17, on a weekday.
    let build = col_of_max(&last7(&[&all[0]], NOW, 0));
    assert!((10..18).contains(&build), "{build}");
}

#[test]
fn a_zone_moves_the_cells() {
    let all = fake();
    let backup_disk = [&all[1]];
    assert_eq!(
        col_of_max(&last7(&backup_disk, NOW, 3 * 3600)),
        5,
        "02:00 UTC is 05:00 at +3"
    );
}

#[test]
fn a_typical_week_needs_two_hours_per_slot_and_averages_them() {
    let week = 7 * 24 * HOUR;
    let slot = NOW - 2 * week;
    let one = hours(&[hour_point(slot, 3600, 1_000)]);
    assert!(
        typical(&[&one], NOW, 0).cells.iter().all(Option::is_none),
        "one hour is not a pattern"
    );
    let two = hours(&[
        hour_point(slot, 3600, 1_000),
        hour_point(slot + week, 3600, 3_000),
    ]);
    let grid = typical(&[&two], NOW, 0);
    let filled: Vec<&Cell> = grid.cells.iter().flatten().collect();
    assert_eq!(filled.len(), 1);
    assert_eq!((filled[0].read, filled[0].samples), (2_000.0, 2));
    assert_eq!(grid.labels[0], "Mon");
    assert!(grid.typical && grid.current.is_none());
    // The slot: the weekday and hour of `slot` (Thu 10 Dec minus two weeks, 12:00).
    assert!(grid.at(3, 12).is_some(), "Thursday 12:00");
}

#[test]
fn a_typical_week_leaves_out_hours_seen_less_than_a_quarter_and_older_than_four_weeks() {
    let week = 7 * 24 * HOUR;
    let faint = hours(&[
        hour_point(NOW - 2 * week, 600, 1),
        hour_point(NOW - week, 600, 1),
    ]);
    assert!(typical(&[&faint], NOW, 0).cells.iter().all(Option::is_none));
    let old = hours(&[
        hour_point(NOW - 5 * week, 3600, 1),
        hour_point(NOW - 6 * week, 3600, 1),
    ]);
    assert!(typical(&[&old], NOW, 0).cells.iter().all(Option::is_none));
    let fake = fake();
    let all: Vec<&Rings> = fake.iter().collect();
    let grid = typical(&all, NOW, 0);
    assert!(
        grid.cells.iter().flatten().count() >= 160,
        "28 days fill nearly every slot"
    );
}

#[test]
fn under_a_quarter_is_blank_up_to_three_quarters_is_partial() {
    let cell = |secs: f32| Cell {
        secs,
        ..Cell::default()
    };
    assert_eq!(kind(Some(&cell(800.0))), Kind::Blank, "22 %");
    assert_eq!(kind(Some(&cell(900.0))), Kind::Partial, "25 %");
    assert_eq!(kind(Some(&cell(2_600.0))), Kind::Partial, "72 %");
    assert_eq!(kind(Some(&cell(2_700.0))), Kind::Full, "75 %");
    assert_eq!(kind(None), Kind::Blank);
    let faint = Cell {
        secs: 800.0,
        read: 5e9,
        ..Cell::default()
    };
    assert_eq!(
        fill(Some(&faint), Metric::Bytes, 1e10),
        CellFill::None,
        "blank is never a ramp color"
    );
}

#[test]
fn bytes_use_a_square_root_scale_and_zero_is_not_missing() {
    let cell = |bytes: f64| Cell {
        read: bytes,
        secs: 3600.0,
        ..Cell::default()
    };
    let max = 1_000_000.0;
    assert_eq!(
        fill(Some(&cell(max / 4.0)), Metric::Bytes, max),
        CellFill::Step(3),
        "linear would give 1"
    );
    assert_eq!(
        fill(Some(&cell(max)), Metric::Bytes, max),
        CellFill::Step(5)
    );
    assert_eq!(
        fill(Some(&cell(0.0)), Metric::Bytes, max),
        CellFill::Step(0)
    );
    assert_ne!(
        fill(Some(&cell(0.0)), Metric::Bytes, max),
        fill(None, Metric::Bytes, max)
    );
}

#[test]
fn busy_uses_the_load_steps_and_a_platform_without_it_is_hatched() {
    let busy = |b: Option<f32>| Cell {
        busy: b,
        secs: 3600.0,
        ..Cell::default()
    };
    assert_eq!(
        fill(Some(&busy(Some(90.0))), Metric::Busy, 0.0),
        CellFill::Load(5)
    );
    assert_eq!(
        fill(Some(&busy(Some(0.0))), Metric::Busy, 0.0),
        CellFill::Load(0)
    );
    assert_eq!(fill(Some(&busy(None)), Metric::Busy, 0.0), CellFill::Hatch);
}

#[test]
fn an_hour_with_no_load_figures_has_no_busy_value() {
    let mut p = hour_point(NOW - HOUR, 3600, 10);
    p.flags = FLAG_NO_LOAD;
    let r = hours(&[p]);
    assert_eq!(last7(&[&r], NOW, 0).at(6, 11).unwrap().busy, None);
    let r = hours(&[hour_point(NOW - HOUR, 3600, 10)]);
    assert_eq!(last7(&[&r], NOW, 0).at(6, 11).unwrap().busy, Some(50.0));
}

#[test]
fn the_pointer_finds_its_cell_and_the_cells_tile_the_area() {
    let area = Rect::from_min_size(pos2(100.0, 50.0), vec2(40.0 + 24.0 * 20.0, 7.0 * 18.0));
    assert_eq!(cell_at(area, pos2(141.0, 51.0)), Some((0, 0)));
    assert_eq!(cell_at(area, pos2(139.0, 51.0)), None, "the label column");
    assert_eq!(
        cell_at(area, pos2(area.right() - 0.5, area.bottom() - 0.5)),
        Some((6, 23))
    );
    assert_eq!(cell_at(area, pos2(100.0, 40.0)), None);
    let first = cell_rect(area, 40.0, 2.0, 0, 0);
    let last = cell_rect(area, 40.0, 2.0, 6, 23);
    assert_eq!(first.min, pos2(140.0, 50.0));
    assert!(
        (last.right() + 2.0 - area.right()).abs() < 0.01
            && (last.bottom() + 2.0 - area.bottom()).abs() < 0.01
    );
}

#[test]
fn the_tooltip_has_the_day_the_numbers_and_the_coverage() {
    let all = fake();
    let picked: Vec<&Rings> = all.iter().collect();
    let grid = last7(&picked, NOW, 0);
    let text = tooltip(&grid, 5, 2);
    assert!(text.starts_with("Wed 9 Dec, 02:00-03:00\n"), "{text}");
    assert!(
        text.contains(" read ") && text.contains(" written") && text.contains("busy "),
        "{text}"
    );
    assert!(text.ends_with("SweepLoom saw 60 of 60 min"), "{text}");
    let blank = tooltip(&grid, 6, 13);
    assert!(
        blank.contains("Thu 10 Dec, 13:00-14:00") && blank.contains("not running"),
        "{blank}"
    );
    let typical = tooltip(&typical(&picked, NOW, 0), 0, 23);
    assert!(
        typical.starts_with("Mon 23:00-00:00\n") && typical.contains("mean of"),
        "{typical}"
    );
}
