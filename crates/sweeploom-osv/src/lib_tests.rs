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

/// One project whose members hold every supported lockfile, each fixture with
/// private entries in it.
fn project_with_every_format(scratch: &Scratch) -> PathBuf {
    let mono = scratch.project("mono", &[]);
    let members: [(&str, &str, &str); 14] = [
        ("yarn1", "yarn.lock", include_str!("fixtures/yarn-v1.lock")),
        (
            "yarn2",
            "yarn.lock",
            include_str!("fixtures/yarn-berry.lock"),
        ),
        (
            "pnpm5",
            "pnpm-lock.yaml",
            include_str!("fixtures/pnpm-v5.yaml"),
        ),
        (
            "pnpm6",
            "pnpm-lock.yaml",
            include_str!("fixtures/pnpm-v6.yaml"),
        ),
        (
            "pnpm9",
            "pnpm-lock.yaml",
            include_str!("fixtures/pnpm-v9.yaml"),
        ),
        ("bun", "bun.lock", include_str!("fixtures/bun.jsonc")),
        (
            "shrink",
            "npm-shrinkwrap.json",
            include_str!("fixtures/shrinkwrap.json"),
        ),
        (
            "poetry",
            "poetry.lock",
            include_str!("fixtures/poetry.toml"),
        ),
        ("uv", "uv.lock", include_str!("fixtures/uv.toml")),
        ("pdm", "pdm.lock", include_str!("fixtures/pdm.toml")),
        (
            "pipenv",
            "Pipfile.lock",
            include_str!("fixtures/pipfile.json"),
        ),
        ("gem", "Gemfile.lock", include_str!("fixtures/gemfile.txt")),
        (
            "dotnet",
            "packages.lock.json",
            include_str!("fixtures/nuget.json"),
        ),
        (
            "gradle",
            "gradle.lockfile",
            include_str!("fixtures/gradle.txt"),
        ),
    ];
    for (dir, name, text) in members {
        let member = scratch.project(&format!("mono/{dir}"), &[(name, text)]);
        assert!(member.is_dir());
    }
    scratch.project(
        "mono/golang",
        &[("go.sum", include_str!("fixtures/go.sum.txt"))],
    );
    mono
}

/// Only the public package versions of every format are sent.
#[test]
fn every_format_sends_only_its_public_packages() {
    let scratch = Scratch::new("formats");
    let mono = project_with_every_format(&scratch);
    let bodies = Mutex::new(Vec::new());
    let post = |_: &str, body: &str| {
        bodies.lock().unwrap().push(body.to_owned());
        let doc: serde_json::Value = serde_json::from_str(body).unwrap();
        let count = doc["queries"].as_array().unwrap().len();
        Ok(serde_json::json!({ "results": vec![serde_json::json!({}); count] }).to_string())
    };
    let get = |_: &str| Err("offline".to_owned());
    let net = ask::Net {
        post: &post,
        get: &get,
    };
    let options = ProjectOptions::with_go_private("github.com/acme, git.corp.example");
    let report = check_projects_net(&[mono], &options, &net).unwrap();
    assert_eq!(report.checked, 25, "{:?}", report.notes);
    assert!(!report.partial);
    let sent = bodies.lock().unwrap().join("\n");
    for private in [
        "@acme",
        "acme-core",
        "acme/internal",
        "corp.example",
        "local-lib",
        "mycompany",
        "lookalike",
        "vendored",
        "wheel-url",
        "snapshot-lib",
        "ranged",
        "aliased",
        "a-url",
        "tooling",
        "\"name\":\"tool\"",
        "mono",
        "sweeploom-osv",
    ] {
        assert!(!sent.contains(private), "{private} left the machine");
    }
    for public in [
        "left-pad",
        "nokogiri",
        "Newtonsoft.Json",
        "guava",
        "zope-interface",
    ] {
        assert!(sent.contains(public), "{public} was not sent");
    }
}

#[test]
fn a_clean_osv_result_still_contains_every_discovered_package() {
    let packages = vec![
        Package {
            name: "left-pad".to_owned(),
            version: "1.3.0".to_owned(),
            ecosystem: "npm".to_owned(),
            source: "npm".to_owned(),
        },
        Package {
            name: "requests".to_owned(),
            version: "2.31.0".to_owned(),
            ecosystem: "PyPI".to_owned(),
            source: "pip".to_owned(),
        },
    ];
    let post = |_: &str, body: &str| {
        let doc: serde_json::Value = serde_json::from_str(body).unwrap();
        let count = doc["queries"].as_array().unwrap().len();
        Ok(serde_json::json!({ "results": vec![serde_json::json!({}); count] }).to_string())
    };
    let get = |_: &str| unreachable!("a clean result has no advisory to fetch");
    let report = check_packages(
        packages.clone(),
        Vec::new(),
        &ask::Net {
            post: &post,
            get: &get,
        },
    )
    .unwrap();

    assert!(report.hits.is_empty());
    assert_eq!(report.checked, 2);
    assert_eq!(report.packages, packages);
}
