//! End to end with a fake OSV: no test opens a connection.

use std::sync::Mutex;

use super::*;
use crate::test_dirs::Scratch;

fn fake_post(bodies: &Mutex<Vec<String>>, body: &str) -> Result<String, String> {
    bodies.lock().unwrap().push(body.to_owned());
    let doc: serde_json::Value = serde_json::from_str(body).unwrap();
    let results: Vec<_> = doc["queries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|query| {
            if query["package"]["name"] == "left-pad" {
                serde_json::json!({"vulns": [{"id": "GHSA-aaaa-bbbb-cccc"}]})
            } else {
                serde_json::json!({})
            }
        })
        .collect();
    Ok(serde_json::json!({ "results": results }).to_string())
}

const LEFT_PAD: &str = r#"{"packages":{
    "node_modules/left-pad":{"version":"1.3.0","resolved":"https://registry.npmjs.org/left-pad/-/left-pad-1.3.0.tgz"},
    "node_modules/@acme/secret":{"version":"1.0.0","resolved":"https://npm.acme.example/@acme/secret/-/s.tgz"}}}"#;

#[test]
fn each_hit_says_which_projects_use_it_and_nothing_private_is_sent() {
    let scratch = Scratch::new("e2e");
    let a = scratch.project("client-secret-repo", &[("package-lock.json", LEFT_PAD)]);
    let b = scratch.project(
        "other",
        &[
            ("package-lock.json", LEFT_PAD),
            (
                "requirements.txt",
                "--index-url https://pypi.acme.example/simple\nacme-core==1.0.0\n",
            ),
        ],
    );
    let bodies = Mutex::new(Vec::new());
    let post = |_: &str, body: &str| fake_post(&bodies, body);
    let get = |_: &str| Err("offline".to_owned());
    let net = ask::Net {
        post: &post,
        get: &get,
    };
    let report = check_projects_with(&[a.clone(), b.clone()], &net).unwrap();
    assert_eq!(report.checked, 1, "one distinct public package version");
    assert_eq!(report.hits.len(), 1);
    assert_eq!(report.hits[0].package, "left-pad");
    assert_eq!(report.hits[0].used_in, [a, b]);
    assert!(!report.partial);
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.ends_with("registry.npmjs.org source were not sent: 1."))
    );
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("requirements.txt uses a package index"))
    );
    let sent = bodies.lock().unwrap().join("\n");
    for private in [
        "client-secret-repo",
        "acme",
        "secret",
        "other",
        "sweeploom-osv",
    ] {
        assert!(!sent.contains(private), "{private} left the machine");
    }
}

#[test]
fn a_cut_by_the_package_cap_makes_the_report_partial() {
    let scratch = Scratch::new("cutpartial");
    let pins: String = (0..project_many::MAX_PACKAGES + 5)
        .map(|i| format!("p{i}==1.0.0\n"))
        .collect();
    let a = scratch.project("a", &[("requirements.txt", &pins)]);
    let bodies = Mutex::new(Vec::new());
    let post = |_: &str, body: &str| fake_post(&bodies, body);
    let get = |_: &str| Err("offline".to_owned());
    let net = ask::Net {
        post: &post,
        get: &get,
    };
    let report = check_projects_with(&[a], &net).unwrap();
    assert!(report.partial);
    assert_eq!(report.checked, project_many::MAX_PACKAGES);
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.starts_with("Stopped after"))
    );
    assert_eq!(
        bodies.lock().unwrap().len(),
        12,
        "6000 queries in batches of 500"
    );
}

#[test]
fn a_missing_single_project_folder_is_still_an_error() {
    let scratch = Scratch::new("missing");
    let net = ask::Net {
        post: &|_, _| unreachable!("no request for a missing folder"),
        get: &|_| unreachable!(),
    };
    assert_eq!(
        check_projects_with(&[scratch.path().join("nope")], &net)
            .err()
            .as_deref(),
        Some("The project folder is unavailable.")
    );
}
