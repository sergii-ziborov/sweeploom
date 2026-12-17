//! Failures, limits and stops. OSV is faked: no test opens a connection.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use super::*;
use crate::fake_osv::{Fake, T0, fast, key, keys};

#[test]
fn one_failed_batch_keeps_the_others_and_the_result_is_partial() {
    let fake = Fake {
        poison: Some("poison"),
        ..Fake::new()
    };
    let mut list = keys(1200);
    list[0] = key("vuln-first");
    list[700] = key("poison");
    list[1100] = key("vuln-last");
    let mut cache = OsvCache::new();
    let out = fake.run(&list, &mut cache, &fast(), T0);
    assert!(out.partial);
    assert_eq!(out.failed_batches, 1);
    assert_eq!(
        out.unchecked.len(),
        500,
        "only the failed batch is unchecked"
    );
    assert!(out.unchecked.contains(&key("poison")));
    assert_eq!(out.by_key.len(), 700);
    assert_eq!(out.by_key[&key("vuln-first")], ["GHSA-vuln-first"]);
    assert_eq!(out.by_key[&key("vuln-last")], ["GHSA-vuln-last"]);
    assert!(
        out.by_key[&key("pkg1")].is_empty(),
        "clean keys are answered"
    );
    assert_eq!(out.requests, 4, "three batches and one retry");
    assert!(out.notes[0].starts_with("1 requests to OSV failed (curl: (28)"));
    assert_eq!(cache.key_count(), 700, "a failed key is not cached");
}

#[test]
fn a_flaky_request_is_retried_once() {
    let fake = Fake::new();
    fake.flaky_first.store(true, Ordering::SeqCst);
    let mut cache = OsvCache::new();
    let out = fake.run(&keys(10), &mut cache, &fast(), T0);
    assert_eq!(out.requests, 2);
    assert_eq!(out.failed_batches, 0);
    assert!(!out.partial && out.unchecked.is_empty());
}

#[test]
fn at_most_two_requests_are_in_flight() {
    let fake = Fake::new();
    let mut cache = OsvCache::new();
    let out = fake.run(&keys(2000), &mut cache, &fast(), T0);
    assert_eq!(out.requests, 4);
    assert!(fake.max_in_flight.load(Ordering::SeqCst) <= 2);
}

#[test]
fn the_request_budget_leaves_the_rest_unchecked() {
    let fake = Fake::new();
    let budget = Budget {
        max_posts: 2,
        ..fast()
    };
    let mut cache = OsvCache::new();
    let out = fake.run(&keys(1200), &mut cache, &budget, T0);
    assert_eq!(out.requests, 2);
    assert_eq!(out.unchecked.len(), 200);
    assert!(out.partial);
    assert!(
        out.notes
            .iter()
            .any(|note| note.contains("limit of 2 requests"))
    );
    let more = fake.run(&keys(1200), &mut cache, &fast(), T0 + 1);
    assert_eq!(
        (more.cached, more.requests),
        (1000, 1),
        "the next run finishes the rest"
    );
    assert!(!more.partial);
}

#[test]
fn too_many_keys_are_cut_with_a_note() {
    let fake = Fake::new();
    let budget = Budget {
        max_keys: 10,
        ..fast()
    };
    let mut cache = OsvCache::new();
    let out = fake.run(&keys(25), &mut cache, &budget, T0);
    assert_eq!(out.by_key.len(), 10);
    assert!(out.partial);
    assert!(out.notes[0].contains("first 10 of 25"));
}

#[test]
fn a_stop_before_the_first_request_sends_nothing() {
    let fake = Fake::new();
    let stop = AtomicBool::new(true);
    let mut cache = OsvCache::new();
    let out = fake.run_stoppable(&keys(50), &mut cache, &fast(), &stop, T0);
    assert_eq!(fake.post_count(), 0);
    assert_eq!(out.unchecked.len(), 50);
    assert!(out.partial);
}

#[test]
fn a_stop_during_the_retry_wait_ends_the_wait() {
    let fake = Fake {
        poison: Some("poison"),
        ..Fake::new()
    };
    let budget = Budget {
        retry_delay: Duration::from_secs(60),
        ..fast()
    };
    let stop = AtomicBool::new(false);
    let mut cache = OsvCache::new();
    let started = std::time::Instant::now();
    let out = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            stop.store(true, Ordering::SeqCst);
        });
        fake.run_stoppable(&[key("poison")], &mut cache, &budget, &stop, T0)
    });
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(out.unchecked.len(), 1);
    assert!(out.partial);
}

#[test]
fn repeated_and_invalid_keys_are_sent_once_or_not_at_all() {
    let fake = Fake::new();
    let bad = PkgKey {
        ecosystem: "crates.io".to_owned(),
        name: "../evil".to_owned(),
        version: "file:../local".to_owned(),
    };
    let list = [key("a"), key("a"), bad, key("b")];
    let mut cache = OsvCache::new();
    let out = fake.run(&list, &mut cache, &fast(), T0);
    assert_eq!(out.by_key.len(), 2);
    let body: Value = serde_json::from_str(&fake.posts.lock().unwrap()[0]).unwrap();
    assert_eq!(body["queries"].as_array().unwrap().len(), 2);
}
