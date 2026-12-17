//! Requests to OSV are faked here: no test opens a connection.

use std::sync::Mutex;

use serde_json::Value;

use super::*;

fn pkg(name: &str) -> Package {
    Package {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        ecosystem: "PyPI".to_owned(),
        source: "requirements.txt".to_owned(),
    }
}

fn packages(count: usize) -> Vec<Package> {
    (0..count).map(|i| pkg(&format!("pkg{i}"))).collect()
}

/// Answers a querybatch: names starting with `vuln` get one advisory.
fn answer(body: &str) -> String {
    let doc: Value = serde_json::from_str(body).unwrap();
    let results: Vec<Value> = doc["queries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|query| {
            if query["package"]["name"]
                .as_str()
                .unwrap()
                .starts_with("vuln")
            {
                serde_json::json!({"vulns": [{"id": "GHSA-aaaa-bbbb-cccc"}]})
            } else {
                serde_json::json!({})
            }
        })
        .collect();
    serde_json::json!({ "results": results }).to_string()
}

fn no_details(_: &str) -> Result<String, String> {
    Err("offline".to_owned())
}

#[test]
fn queries_go_out_in_batches_of_500() {
    let sizes = Mutex::new(Vec::new());
    let post = |_: &str, body: &str| {
        let doc: Value = serde_json::from_str(body).unwrap();
        sizes
            .lock()
            .unwrap()
            .push(doc["queries"].as_array().unwrap().len());
        Ok(answer(body))
    };
    let net = Net {
        post: &post,
        get: &no_details,
    };
    let resolved = resolve(&packages(1200), &net).unwrap();
    assert_eq!(*sizes.lock().unwrap(), [500, 500, 200]);
    assert_eq!(resolved.unchecked, 0);
    assert!(resolved.notes.is_empty());
}

#[test]
fn a_failed_batch_is_a_partial_result_and_the_other_batches_are_kept() {
    let calls = Mutex::new(0);
    let post = |_: &str, body: &str| {
        let mut calls = calls.lock().unwrap();
        *calls += 1;
        if *calls == 2 {
            Err("curl: (28) Operation timed out".to_owned())
        } else {
            Ok(answer(body))
        }
    };
    let net = Net {
        post: &post,
        get: &no_details,
    };
    let mut list = packages(1200);
    list[0] = pkg("vuln-first");
    list[1100] = pkg("vuln-last");
    list[700] = pkg("vuln-lost");
    let resolved = resolve(&list, &net).unwrap();
    assert_eq!(
        resolved.unchecked, 500,
        "only the failed batch is unchecked"
    );
    let hit_names: Vec<_> = resolved
        .hits
        .iter()
        .map(|hit| hit.package.as_str())
        .collect();
    assert_eq!(hit_names, ["vuln-first", "vuln-last"]);
    let note = &resolved.notes[0];
    assert!(note.starts_with("1 of 3 requests to OSV failed (curl: (28) Operation timed out)"));
    assert!(note.contains("500 of 1200"));
    assert!(note.contains("partial"));
}

#[test]
fn a_check_where_every_request_failed_is_still_an_error() {
    let post = |_: &str, _: &str| Err("curl is not available".to_owned());
    let net = Net {
        post: &post,
        get: &no_details,
    };
    assert_eq!(
        resolve(&packages(3), &net).err().as_deref(),
        Some("curl is not available")
    );
}

#[test]
fn a_reply_with_the_wrong_number_of_results_fails_only_that_batch() {
    let calls = Mutex::new(0);
    let post = |_: &str, body: &str| {
        let mut calls = calls.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            Ok(r#"{"results":[{}]}"#.to_owned())
        } else {
            Ok(answer(body))
        }
    };
    let net = Net {
        post: &post,
        get: &no_details,
    };
    let resolved = resolve(&packages(600), &net).unwrap();
    assert_eq!(resolved.unchecked, 500);
    assert!(resolved.notes[0].contains("different number of results"));
}

#[test]
fn a_query_body_names_packages_and_versions_and_no_paths() {
    let list = [pkg("requests"), pkg("urllib3")];
    let queries: Vec<(&Package, Option<&str>)> = list.iter().map(|pkg| (pkg, None)).collect();
    let body = query::body(&queries);
    let doc: Value = serde_json::from_str(&body).unwrap();
    let mut keys: Vec<_> = doc["queries"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    keys.sort();
    assert_eq!(keys, ["package", "version"]);
    assert!(!body.contains('\\') && !body.contains("requirements.txt"));
}

#[test]
fn hits_carry_aliases_cvss_and_kind_and_withdrawn_advisories_are_left_out() {
    let post = |_: &str, body: &str| {
        let doc: Value = serde_json::from_str(body).unwrap();
        let count = doc["queries"].as_array().unwrap().len();
        let one = serde_json::json!({"vulns": [{"id": "GHSA-live"}, {"id": "GHSA-gone"}]});
        Ok(serde_json::json!({ "results": vec![one; count] }).to_string())
    };
    let get = |url: &str| {
        Ok(if url.ends_with("GHSA-gone") {
            r#"{"id":"GHSA-gone","withdrawn":"2024-01-01T00:00:00Z"}"#.to_owned()
        } else {
            r#"{"id":"GHSA-live","aliases":["CVE-2024-1"],"published":"2024-01-01T00:00:00Z",
                "database_specific":{"informational":"unmaintained"},
                "severity":[{"type":"CVSS_V3","score":"CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"}]}"#
                .to_owned()
        })
    };
    let net = Net {
        post: &post,
        get: &get,
    };
    let resolved = resolve(&[pkg("one")], &net).unwrap();
    assert_eq!(resolved.hits.len(), 1);
    let hit = &resolved.hits[0];
    assert_eq!(hit.id, "GHSA-live");
    assert_eq!(hit.aliases, ["CVE-2024-1"]);
    assert_eq!(hit.severity, "CRITICAL");
    assert!(hit.cvss.as_deref().unwrap().starts_with("CVSS:3.1/"));
    assert_eq!(hit.kind, crate::Kind::Unmaintained);
    assert_eq!(hit.published, "2024-01-01T00:00:00Z");
}
