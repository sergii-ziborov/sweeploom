//! The recorder's logic step by step with fake counters, a fake backend and a temp folder: intervals,
//! identity, files, resets, the "turned off" state, and the thread's panic guard.

use std::collections::VecDeque;
use std::time::Duration;

use sweeploom_disks::activity::NO_TEMP;
use sweeploom_disks::activity::fake::FakeCounters;
use sweeploom_disks::fake::FakeBackend;

use super::super::tests::scratch;
use super::*;
use crate::metrics_gate::{Gate, Level, Who};

pub(super) const NOW: u32 = 1_796_904_000;

/// Reads the inner source `every` times per call, as the cumulative counters would have moved over a
/// longer wait.
pub(super) struct Skip(FakeCounters, usize);

impl CounterSource for Skip {
    fn devices(&mut self) -> Vec<Device> {
        self.0.devices()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        (1..self.1).for_each(|_| drop(self.0.read()));
        self.0.read()
    }
}

/// Plays back a list of readings of one disk.
pub(super) struct Script(VecDeque<Vec<(String, Result<Counters, DiskError>)>>);

impl CounterSource for Script {
    fn devices(&mut self) -> Vec<Device> {
        vec![Device {
            local: "disk0".into(),
            number: Some(0),
            name: "Disk 0".into(),
        }]
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        self.0.pop_front().unwrap_or_default()
    }
}

pub(super) fn counters(second: u64, bytes: u64) -> Counters {
    Counters {
        clock_100ns: 1_000_000_000 + second * 10_000_000,
        read_bytes: bytes,
        write_bytes: bytes / 2,
        reads: bytes / 4096,
        writes: bytes / 8192,
        read_time_100ns: Some(bytes),
        write_time_100ns: Some(bytes),
        idle_100ns: Some(second * 9_000_000),
        ..Counters::default()
    }
}

pub(super) fn script(list: Vec<Result<Counters, DiskError>>) -> Box<Script> {
    Box::new(Script(
        list.into_iter()
            .map(|r| vec![("disk0".to_owned(), r)])
            .collect(),
    ))
}

pub(super) fn core(source: Box<dyn CounterSource>, backend: bool, store: Store) -> Core {
    let backend: Option<Box<dyn DiskBackend>> = backend.then(|| Box::new(FakeBackend::new()) as _);
    Core::new(source, backend, store, false)
}

pub(super) fn run(core: &mut Core, steps: u32) {
    (0..steps).for_each(|i| core.step(NOW + i));
}

#[test]
fn live_steps_fill_the_fast_ring_with_one_second_points_and_the_first_read_is_only_a_baseline() {
    let mut core = core(
        Box::new(FakeCounters::new()),
        false,
        Store::memory(scratch("rec-live")),
    );
    run(&mut core, 6);
    let series = core.series();
    assert_eq!(series.len(), 2);
    assert_eq!(series[0].key, "local:disk0");
    assert_eq!(series[0].fast.len(), 5);
    assert!(series[0].fast.iter().all(|p| p.secs == 1 && p.read > 0));
    assert_eq!(
        series[0].fast.iter().next_back().map(|p| p.at),
        Some(NOW + 5)
    );
    assert!(
        !series[0].minute.is_empty() && series[0].hour.len() == 1,
        "folded into the minute and the hour"
    );
    assert_eq!(*core.state(), State::Running);
}

#[test]
fn a_sixty_second_background_read_makes_a_sixty_second_point_with_the_same_bytes() {
    let mut live = core(
        Box::new(FakeCounters::new()),
        false,
        Store::memory(scratch("rec-a")),
    );
    let mut slow = core(
        Box::new(Skip(FakeCounters::new(), 60)),
        false,
        Store::memory(scratch("rec-b")),
    );
    live.step(NOW);
    slow.step(NOW);
    (1..=60).for_each(|i| live.step(NOW + i));
    slow.step(NOW + 60);
    let sum: u64 = live.series()[0].fast.iter().map(|p| p.read).sum();
    let one = slow.series()[0].fast.iter().next_back().copied().unwrap();
    assert_eq!(one.secs, 60);
    assert!(
        one.read.abs_diff(sum) <= 60,
        "{} against {sum}: only peaks are lost",
        one.read
    );
}

#[test]
fn the_gate_gives_one_second_in_live_and_a_minute_in_the_background() {
    let gate = Gate::new();
    assert_eq!(gate.interval(Who::Disks), Some(Duration::from_secs(60)));
    gate.want(Who::Disks, Level::Live);
    assert_eq!(gate.interval(Who::Disks), Some(Duration::from_secs(1)));
}

#[test]
fn the_temperature_and_its_thresholds_come_from_the_backend_every_five_minutes() {
    let mut core = core(
        Box::new(FakeCounters::new()),
        true,
        Store::memory(scratch("rec-temp")),
    );
    run(&mut core, 3);
    let series = core.series();
    assert_eq!(
        series[0]
            .fast
            .iter()
            .filter(|p| p.temp_c != NO_TEMP)
            .count(),
        1,
        "one reading"
    );
    assert!(series[0].info.crit_c.is_some() && series[0].info.warn_c.is_some());
    let first = core.series()[0]
        .fast
        .iter()
        .find(|p| p.temp_c != NO_TEMP)
        .map(|p| p.at);
    assert_eq!(first, Some(NOW + 1), "the first point after the read");
    core.step(NOW + 299);
    core.step(NOW + 301);
    assert_eq!(
        core.series()[0]
            .fast
            .iter()
            .filter(|p| p.temp_c != NO_TEMP)
            .count(),
        2,
        "again after 300 s"
    );
}

#[test]
fn a_counter_reset_is_a_gap_and_recording_goes_on() {
    let list = vec![
        Ok(counters(0, 1_000_000)),
        Ok(counters(1, 2_000_000)),
        Ok(counters(2, 500)),
        Ok(counters(3, 700_000)),
    ];
    let mut core = core(script(list), false, Store::memory(scratch("rec-reset")));
    run(&mut core, 4);
    let fast = &core.series()[0].fast;
    assert_eq!(
        fast.len(),
        2,
        "the reset interval is dropped: {:?}",
        fast.iter().map(|p| p.at).collect::<Vec<_>>()
    );
    assert_eq!(
        fast.iter().map(|p| p.at).collect::<Vec<_>>(),
        [NOW + 1, NOW + 3]
    );
}

#[test]
fn counters_that_stay_zero_for_ten_seconds_mean_windows_has_them_off() {
    let zero = |s| Ok(counters(s, 0));
    let mut watching = Core::new(
        script((0..14).map(zero).collect()),
        None,
        Store::memory(scratch("rec-off")),
        true,
    );
    let mut plain = core(
        script((0..14).map(zero).collect()),
        false,
        Store::memory(scratch("rec-on")),
    );
    for second in 0..14 {
        watching.step(NOW + second);
        plain.step(NOW + second);
        let expect = if second >= 10 {
            State::Off
        } else {
            State::Running
        };
        assert_eq!(*watching.state(), expect, "after {second} s");
    }
    assert_eq!(*plain.state(), State::Running, "only Windows looks for it");
}

#[test]
fn all_reads_failing_say_why_and_a_good_read_clears_it() {
    let bad = || Err(DiskError::Io("The disk said no.".into()));
    let list = vec![bad(), bad(), Ok(counters(2, 10)), Ok(counters(3, 20))];
    let mut core = core(script(list), false, Store::memory(scratch("rec-fail")));
    core.step(NOW);
    core.step(NOW + 1);
    assert_eq!(*core.state(), State::Failed("The disk said no.".into()));
    core.step(NOW + 2);
    core.step(NOW + 3);
    assert_eq!(*core.state(), State::Running);
}

#[test]
fn a_source_without_disks_is_unavailable() {
    let mut core = core(Box::new(Empty), false, Store::memory(scratch("rec-none")));
    core.step(NOW);
    assert_eq!(*core.state(), State::Unavailable);
}

pub(super) struct Empty;

impl CounterSource for Empty {
    fn devices(&mut self) -> Vec<Device> {
        Vec::new()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        Vec::new()
    }
}

pub(super) struct Panics;

impl CounterSource for Panics {
    fn devices(&mut self) -> Vec<Device> {
        Vec::new()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        panic!("the reader broke");
    }
}
