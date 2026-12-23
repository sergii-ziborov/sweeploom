use super::*;
use crate::test_dirs::Scratch;

fn key(name: &str) -> PkgKey {
    PkgKey::new("npm", name, "1.0.0").unwrap()
}

fn advisory(id: &str, modified: &str) -> Advisory {
    crate::advisory::parse(&format!(
        r#"{{"id":"{id}","summary":"s","modified":"{modified}"}}"#
    ))
    .unwrap()
}

#[test]
fn ids_are_fresh_for_a_day() {
    let mut cache = OsvCache::new();
    cache.put_ids(key("a"), vec!["GHSA-1".to_owned()], 1000);
    assert_eq!(
        cache.fresh_ids(&key("a"), 1000 + KEY_TTL - 1).unwrap().0,
        ["GHSA-1"]
    );
    assert!(cache.fresh_ids(&key("a"), 1000 + KEY_TTL).is_none());
    assert_eq!(
        cache.any_ids(&key("a")).unwrap().1,
        1000,
        "old answers stay for offline use"
    );
    assert!(cache.fresh_ids(&key("b"), 1000).is_none());
}

#[test]
fn advisories_are_fresh_for_a_week_unless_modified_is_newer() {
    let mut cache = OsvCache::new();
    cache.put_advisory(advisory("GHSA-1", "2024-01-01T00:00:00Z"), 500);
    assert!(
        cache
            .fresh_advisory("GHSA-1", 500 + ADVISORY_TTL - 1, None)
            .is_some()
    );
    assert!(
        cache
            .fresh_advisory("GHSA-1", 500 + ADVISORY_TTL, None)
            .is_none()
    );
    let same = Some("2024-01-01T00:00:00Z");
    let newer = Some("2024-06-01T00:00:00Z");
    assert!(cache.fresh_advisory("GHSA-1", 600, same).is_some());
    assert!(cache.fresh_advisory("GHSA-1", 600, newer).is_none());
    assert!(cache.any_advisory("GHSA-1").is_some());
}

#[test]
fn the_file_round_trips_and_is_replaced_atomically() {
    let scratch = Scratch::new("cache");
    let path = scratch.path().join("sub").join("osv-cache.json");
    let mut cache = OsvCache::new();
    cache.put_ids(key("a"), vec!["GHSA-1".to_owned()], 42);
    cache.put_ids(key("clean"), Vec::new(), 43);
    cache.put_advisory(advisory("GHSA-1", "m"), 44);
    cache.save(&path).unwrap();
    assert!(!path.with_extension("json.tmp").exists());
    let loaded = OsvCache::load(&path);
    assert_eq!((loaded.key_count(), loaded.advisory_count()), (2, 1));
    assert_eq!(
        loaded.any_ids(&key("a")).unwrap(),
        (&["GHSA-1".to_owned()][..], 42)
    );
    assert!(loaded.any_ids(&key("clean")).unwrap().0.is_empty());
    cache.put_ids(key("c"), Vec::new(), 45);
    cache.save(&path).unwrap();
    assert_eq!(OsvCache::load(&path).key_count(), 3);
}

#[test]
fn a_missing_corrupt_or_foreign_file_is_an_empty_cache() {
    let scratch = Scratch::new("cache-bad");
    let path = scratch.path().join("osv-cache.json");
    assert_eq!(OsvCache::load(&path).key_count(), 0);
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(OsvCache::load(&path).key_count(), 0);
    std::fs::write(&path, r#"{"version":99,"keys":[{"key":{"ecosystem":"npm","name":"a","version":"1"},"ids":[],"at":1}]}"#).unwrap();
    assert_eq!(OsvCache::load(&path).key_count(), 0);
}

#[test]
fn version_one_records_are_incomplete_and_start_empty() {
    let scratch = Scratch::new("cache-v1");
    let path = scratch.path().join("osv-cache.json");
    std::fs::write(
        &path,
        r#"{"version":1,"keys":[{"key":{"ecosystem":"npm","name":"a","version":"1.0.0"},"ids":["GHSA-1"],"at":42}],"advisories":[]}"#,
    )
    .unwrap();
    assert_eq!(OsvCache::load(&path).key_count(), 0);
}

#[test]
fn detailed_advisories_survive_the_file_round_trip() {
    let scratch = Scratch::new("cache-details");
    let path = scratch.path().join("osv-cache.json");
    let mut cache = OsvCache::new();
    let detail = crate::advisory::parse(
        r#"{"id":"GHSA-1","details":"Long description",
        "references":[{"url":"https://example.com/advisory"}]}"#,
    )
    .unwrap();
    cache.put_advisory(detail, 44);
    cache.save(&path).unwrap();
    let loaded = OsvCache::load(&path);
    let detail = loaded.any_advisory("GHSA-1").unwrap();
    assert_eq!(detail.description, "Long description");
    assert_eq!(detail.references, ["https://example.com/advisory"]);
}

#[test]
fn the_file_holds_no_path() {
    let scratch = Scratch::new("cache-clean");
    let path = scratch.path().join("osv-cache.json");
    let mut cache = OsvCache::new();
    cache.put_ids(key("a"), Vec::new(), 1);
    cache.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains(scratch.path().to_string_lossy().as_ref()));
}
