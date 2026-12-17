//! What the cache saves, and what a request never carries. OSV is faked.

use serde_json::Value;

use super::*;
use crate::cache::{ADVISORY_TTL, KEY_TTL};
use crate::fake_osv::{Fake, T0, fast, key, keys};
use crate::test_dirs::Scratch;

#[test]
fn a_cache_hit_sends_nothing() {
    let fake = Fake::new();
    let mut list = keys(30);
    list[3] = key("vuln-a");
    let mut cache = OsvCache::new();
    let first = fake.run(&list, &mut cache, &fast(), T0);
    assert_eq!((fake.post_count(), fake.get_count()), (1, 1));
    let second = fake.run(&list, &mut cache, &fast(), T0 + 60);
    assert_eq!((fake.post_count(), fake.get_count()), (1, 1));
    assert_eq!(second.requests, 0);
    assert_eq!(second.cached, 30);
    assert_eq!(second.by_key, first.by_key);
    assert_eq!(second.advisories, first.advisories);
    assert!(!second.partial);
}

#[test]
fn keys_expire_after_a_day_and_advisories_after_a_week() {
    let fake = Fake::new();
    let list = [key("vuln-a")];
    let mut cache = OsvCache::new();
    fake.run(&list, &mut cache, &fast(), T0);
    fake.run(&list, &mut cache, &fast(), T0 + KEY_TTL - 1);
    assert_eq!(fake.post_count(), 1, "still fresh a second before 24 h");
    fake.run(&list, &mut cache, &fast(), T0 + KEY_TTL);
    assert_eq!(fake.post_count(), 2, "ids asked again at 24 h");
    assert_eq!(fake.get_count(), 1, "the advisory is kept for 7 d");
    fake.run(&list, &mut cache, &fast(), T0 + ADVISORY_TTL);
    assert_eq!(fake.post_count(), 3);
    assert_eq!(fake.get_count(), 2, "the advisory is fetched again at 7 d");
}

#[test]
fn a_newer_modified_time_refetches_the_advisory() {
    let fake = Fake::new();
    let list = [key("vuln-a")];
    let mut cache = OsvCache::new();
    fake.run(&list, &mut cache, &fast(), T0);
    *fake.modified.lock().unwrap() = "2025-05-05T00:00:00Z".to_owned();
    let out = fake.run(&list, &mut cache, &fast(), T0 + KEY_TTL);
    assert_eq!(fake.get_count(), 2);
    assert_eq!(
        out.advisories["GHSA-vuln-a"].modified,
        "2025-05-05T00:00:00Z"
    );
}

#[test]
fn offline_shows_the_cached_answer_with_its_age() {
    let fake = Fake::new();
    let list = [key("vuln-a"), key("other")];
    let mut cache = OsvCache::new();
    fake.run(&list, &mut cache, &fast(), T0);
    fake.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let later = T0 + 3 * KEY_TTL;
    let out = fake.run(&list, &mut cache, &fast(), later);
    assert!(out.partial);
    assert_eq!(out.by_key[&key("vuln-a")], ["GHSA-vuln-a"]);
    assert_eq!(out.checked_at[&key("vuln-a")], T0);
    assert_eq!(out.advisories["GHSA-vuln-a"].summary, "About GHSA-vuln-a");
    assert!(out.unchecked.is_empty());
    let new = fake.run(&[key("never-seen")], &mut cache, &fast(), later);
    assert_eq!(new.unchecked, [key("never-seen")]);
    assert!(new.by_key.is_empty());
}

#[test]
fn hydration_is_capped_per_run_and_resumed_by_the_next() {
    let fake = Fake::new();
    let list: Vec<PkgKey> = (0..10).map(|i| key(&format!("vuln-{i}"))).collect();
    let budget = Budget {
        max_hydrate: 4,
        ..fast()
    };
    let mut cache = OsvCache::new();
    let out = fake.run(&list, &mut cache, &budget, T0);
    assert_eq!(fake.get_count(), 4);
    assert_eq!((out.advisories.len(), out.unhydrated), (4, 6));
    assert!(
        out.notes
            .iter()
            .any(|note| note.contains("6 advisory details"))
    );
    assert!(
        !out.partial,
        "missing details do not make the check partial"
    );
    let out = fake.run(&list, &mut cache, &budget, T0 + 1);
    assert_eq!(fake.get_count(), 8);
    assert_eq!(out.requests, 0, "ids come from the cache");
    assert_eq!((out.advisories.len(), out.unhydrated), (8, 2));
}

#[test]
fn every_id_is_hydrated_when_the_cap_allows() {
    let fake = Fake::new();
    let list: Vec<PkgKey> = (0..20).map(|i| key(&format!("vuln-{i}"))).collect();
    let mut cache = OsvCache::new();
    let out = fake.run(&list, &mut cache, &fast(), T0);
    assert_eq!(fake.get_count(), 20);
    assert_eq!(out.advisories.len(), 20);
    assert_eq!(out.unhydrated, 0);
    let advisory = &out.advisories["GHSA-vuln-3"];
    assert_eq!(advisory.aliases, ["CVE-2024-0001"]);
    assert_eq!(advisory.severity, "HIGH");
    assert!(advisory.cvss.as_deref().unwrap().starts_with("CVSS:3.1/"));
}

#[test]
fn withdrawn_advisories_are_dropped_and_informational_ones_are_marked() {
    let fake = Fake::new();
    let list = [key("gone-a"), key("rustsec-a"), key("vuln-a")];
    let mut cache = OsvCache::new();
    let out = fake.run(&list, &mut cache, &fast(), T0);
    assert!(out.by_key[&key("gone-a")].is_empty());
    assert!(!out.advisories.contains_key("GHSA-gone-a"));
    assert_eq!(
        out.advisories["GHSA-rustsec-a"].kind,
        crate::Kind::Unmaintained
    );
    assert_eq!(
        out.advisories["GHSA-vuln-a"].kind,
        crate::Kind::Vulnerability
    );
    assert_eq!(out.by_key[&key("rustsec-a")], ["GHSA-rustsec-a"]);
    let again = fake.run(&list, &mut cache, &fast(), T0 + 1);
    assert!(
        again.by_key[&key("gone-a")].is_empty(),
        "still withdrawn from the cache"
    );
}

#[test]
fn the_cache_file_carries_answers_into_the_next_session() {
    let scratch = Scratch::new("cache-file");
    let path = scratch.path().join("deep").join("osv-cache.json");
    let fake = Fake::new();
    let list = [key("vuln-a"), key("clean")];
    let mut cache = OsvCache::new();
    let first = fake.run(&list, &mut cache, &fast(), T0);
    cache.save(&path).unwrap();
    let mut loaded = OsvCache::load(&path);
    let second = fake.run(&list, &mut loaded, &fast(), T0 + 5);
    assert_eq!((fake.post_count(), fake.get_count()), (1, 1));
    assert_eq!(second.by_key, first.by_key);
    assert_eq!(second.advisories, first.advisories);
}

#[test]
fn no_request_carries_a_path_or_a_project_name() {
    let scratch = Scratch::new("no-paths");
    let project = scratch.project(
        "secret-client-repo",
        &[(
            "Cargo.lock",
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n",
        )],
    );
    // The key is all that leaves: a path never becomes part of a key.
    let fake = Fake::new();
    let mut cache = OsvCache::new();
    fake.run(&[key("serde"), key("vuln-a")], &mut cache, &fast(), T0);
    let bodies = fake.posts.lock().unwrap().clone();
    assert_eq!(bodies.len(), 1);
    let body = &bodies[0];
    let project_text = project.to_string_lossy().into_owned();
    let scratch_text = scratch.path().to_string_lossy().into_owned();
    for fragment in [
        project_text.as_str(),
        scratch_text.as_str(),
        "secret-client-repo",
        "Cargo.lock",
        "\\",
        "C:/",
    ] {
        assert!(!body.contains(fragment), "body leaks {fragment}: {body}");
    }
    let doc: Value = serde_json::from_str(body).unwrap();
    for query in doc["queries"].as_array().unwrap() {
        let mut top: Vec<_> = query.as_object().unwrap().keys().cloned().collect();
        top.sort();
        assert_eq!(top, ["package", "version"]);
        let mut inner: Vec<_> = query["package"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        inner.sort();
        assert_eq!(inner, ["ecosystem", "name"]);
    }
}
