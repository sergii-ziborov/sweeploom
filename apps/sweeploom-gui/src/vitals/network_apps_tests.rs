//! Network Apps keeps process rows in place while their live counters change.

use std::collections::{HashMap, HashSet};

use sweeploom_core::ProcessKey;

use super::{PerApp, rows};

fn key(pid: u32) -> ProcessKey {
    ProcessKey {
        pid,
        started_at_unix_ms: 1,
    }
}

fn app(name: &str, open: usize, remotes: &[&str], rx: u64, tx: u64, rate: f64) -> PerApp {
    PerApp {
        name: name.to_owned(),
        open,
        remotes: remotes
            .iter()
            .map(|host| (*host).to_owned())
            .collect::<HashSet<_>>(),
        rx,
        tx,
        rate: (rate, 0.0),
    }
}

fn sample(entries: Vec<(ProcessKey, PerApp)>) -> HashMap<ProcessKey, PerApp> {
    entries.into_iter().collect()
}

fn titles(rows: &[super::super::rows::AppRow]) -> Vec<&str> {
    rows.iter().map(|row| row.title.as_str()).collect()
}

#[test]
fn live_counter_changes_update_cells_without_moving_process_rows() {
    let (alpha, beta) = (key(10), key(20));
    let mut order = Vec::new();
    let first = rows(
        sample(vec![
            (alpha, app("alpha", 4, &["one.example"], 100, 50, 10.0)),
            (beta, app("beta", 2, &["two.example"], 200, 50, 20.0)),
        ]),
        false,
        &mut order,
    );
    assert_eq!(titles(&first), ["alpha", "beta"]);

    let next = rows(
        sample(vec![
            (
                alpha,
                app("alpha", 1, &["one.example", "new.example"], 100, 50, 0.0),
            ),
            (beta, app("beta", 9, &["two.example"], 200, 50, 0.0)),
        ]),
        false,
        &mut order,
    );
    assert_eq!(titles(&next), ["alpha", "beta"]);
    assert_eq!(next[0].cells[0], "1");
    assert_eq!(next[0].cells[1], "2");
    assert_eq!(next[1].cells[0], "9");
}

#[test]
fn new_processes_append_by_rank_and_departed_processes_disappear() {
    let (alpha, beta, charlie, delta) = (key(10), key(20), key(30), key(40));
    let mut order = Vec::new();
    let _ = rows(
        sample(vec![
            (alpha, app("alpha", 4, &[], 0, 0, 0.0)),
            (beta, app("beta", 2, &[], 0, 0, 0.0)),
        ]),
        false,
        &mut order,
    );

    let next = rows(
        sample(vec![
            (beta, app("beta", 1, &[], 0, 0, 0.0)),
            (delta, app("delta", 8, &[], 0, 0, 0.0)),
            (charlie, app("charlie", 8, &[], 0, 0, 0.0)),
        ]),
        false,
        &mut order,
    );
    assert_eq!(titles(&next), ["beta", "charlie", "delta"]);
}

#[test]
fn a_fresh_list_uses_the_selected_metric_and_a_stable_tie_break() {
    let (high, low, tied_a, tied_b) = (key(40), key(10), key(30), key(20));
    let mut order = Vec::new();
    let rows = rows(
        sample(vec![
            (high, app("high", 3, &[], 100, 0, 0.0)),
            (low, app("low", 1, &[], 900, 0, 0.0)),
            (tied_a, app("tied-a", 2, &[], 500, 0, 0.0)),
            (tied_b, app("tied-b", 2, &[], 500, 0, 0.0)),
        ]),
        true,
        &mut order,
    );
    assert_eq!(titles(&rows), ["low", "tied-b", "tied-a", "high"]);
}
