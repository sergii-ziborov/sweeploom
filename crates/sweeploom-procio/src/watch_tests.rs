use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::OpenKind;

fn file(path: &str, read: bool, write: bool) -> Outcome {
    Outcome::File(OpenFile {
        path: PathBuf::from(path),
        kind: OpenKind::File,
        read,
        write,
    })
}

fn collect(groups: Vec<Vec<(SkipKey, u8)>>, limits: Limits) -> Vec<(usize, Listing)> {
    let work = |_member: usize, item: u8, _shared: &Shared| match item {
        0 => file("/a", true, false),
        1 => file("/a", false, true),
        2 => file("/b", true, true),
        3 => Outcome::NotFile,
        4 => Outcome::Failed,
        _ => {
            std::thread::sleep(Duration::from_millis(60));
            file("/slow", true, false)
        }
    };
    let mut seen = Vec::new();
    run(groups, &limits, work, &NO_HOOKS, &mut |member, listing| {
        seen.push((member, listing));
    });
    seen
}

#[test]
fn members_stream_in_order_with_dedupe_and_counts() {
    let groups = vec![
        vec![((1, 1), 0), ((1, 2), 1), ((1, 3), 3), ((1, 4), 4)],
        Vec::new(),
        vec![((3, 1), 2)],
    ];
    let seen = collect(groups, Limits::default());
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0].0, 0);
    let Listing::Files {
        items,
        skipped,
        timed_out,
        truncated,
    } = &seen[0].1
    else {
        panic!("files");
    };
    assert_eq!(items.len(), 1, "one path, opened twice");
    assert!(items[0].read && items[0].write, "access is OR-ed");
    assert_eq!(*skipped, 1);
    assert!(!timed_out && !truncated);
    assert!(matches!(&seen[1].1, Listing::Files { items, .. } if items.is_empty()));
    assert!(matches!(&seen[2].1, Listing::Files { items, .. } if items.len() == 1));
}

#[test]
fn max_items_truncates() {
    let limits = Limits {
        max_items: 1,
        ..Limits::default()
    };
    let seen = collect(vec![vec![((1, 1), 0), ((1, 2), 2)]], limits);
    assert!(matches!(
        &seen[0].1,
        Listing::Files { items, truncated: true, .. } if items.len() == 1
    ));
}

#[test]
fn budget_ends_the_batch_with_partial_lists() {
    let limits = Limits {
        budget: Duration::from_millis(250),
        ..Limits::default()
    };
    let groups = vec![
        (1..=8).map(|handle| ((1, handle), 9)).collect(),
        vec![((2, 1), 0)],
    ];
    let started = Instant::now();
    let seen = collect(groups, limits);
    assert!(started.elapsed() < Duration::from_millis(1_000));
    assert_eq!(seen.len(), 2);
    assert!(
        matches!(&seen[0].1, Listing::Files { timed_out: true, items, .. } if !items.is_empty())
    );
    assert!(matches!(
        &seen[1].1,
        Listing::Files {
            timed_out: true,
            ..
        }
    ));
    assert!(!skipped((1, 2)), "a budget stop is not a stall");
}

#[test]
fn a_hang_at_the_deadline_is_still_abandoned() {
    let limits = Limits {
        budget: Duration::from_millis(250),
        ..Limits::default()
    };
    let work = |_member: usize, _item: u8, _shared: &Shared| {
        std::thread::sleep(Duration::from_millis(1_200));
        Outcome::NotFile
    };
    let mut seen = Vec::new();
    let started = Instant::now();
    run(
        vec![vec![((9_999, 1), 0_u8)]],
        &limits,
        work,
        &NO_HOOKS,
        &mut |member, listing| seen.push((member, listing)),
    );
    assert!(started.elapsed() < Duration::from_millis(1_000));
    assert!(matches!(
        &seen[0].1,
        Listing::Files {
            timed_out: true,
            ..
        }
    ));
    assert!(skipped((9_999, 1)), "the stuck handle must be remembered");
}
