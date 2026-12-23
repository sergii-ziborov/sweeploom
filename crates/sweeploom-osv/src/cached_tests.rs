use std::collections::HashMap;
use std::path::PathBuf;

use super::*;
use crate::advisory::Advisory;
use crate::project_many::Many;
use crate::{Package, PkgKey, QueryOutcome};

fn package(name: &str, version: &str) -> Package {
    Package {
        name: name.to_owned(),
        version: version.to_owned(),
        ecosystem: "npm".to_owned(),
        source: "package-lock.json".to_owned(),
    }
}

fn detail(id: &str) -> Advisory {
    crate::advisory::parse(&format!(
        r#"{{"id":"{id}","summary":"Bad","details":"Long description",
        "severity":"HIGH","references":[{{"url":"https://example.com/advisory"}}],
        "affected":[{{"package":{{"name":"left-pad","ecosystem":"npm"}},
        "ranges":[{{"type":"SEMVER","events":[{{"fixed":"1.0.1"}}]}}]}}]}}"#
    ))
    .unwrap()
}

#[test]
fn outcome_becomes_a_report_without_losing_folder_usage_or_missing_details() {
    let packages = vec![
        package("left-pad", "1.0.0"),
        package("other", "2.0.0"),
        package("unchecked", "3.0.0"),
    ];
    let keys: Vec<PkgKey> = packages.iter().map(PkgKey::from).collect();
    let many = Many {
        packages,
        used_in: vec![
            vec![PathBuf::from("/work/a"), PathBuf::from("/work/b")],
            vec![PathBuf::from("/work/a")],
            vec![PathBuf::from("/work/c")],
        ],
        notes: vec!["Read lockfiles".to_owned()],
        cut: false,
    };
    let mut outcome = QueryOutcome {
        by_key: HashMap::from([
            (keys[0].clone(), vec!["GHSA-1".to_owned()]),
            (keys[1].clone(), vec!["GHSA-2".to_owned()]),
        ]),
        advisories: HashMap::from([("GHSA-1".to_owned(), detail("GHSA-1"))]),
        unchecked: vec![keys[2].clone()],
        unhydrated: 1,
        partial: true,
        notes: vec!["One request failed".to_owned()],
        ..QueryOutcome::default()
    };
    let report = report_from_outcome(many, &mut outcome);
    assert_eq!(report.checked, 2);
    assert_eq!(report.hits.len(), 2);
    assert_eq!(
        report.hits[0].used_in,
        vec![PathBuf::from("/work/a"), PathBuf::from("/work/b")]
    );
    assert_eq!(report.hits[0].fixed, ["1.0.1"]);
    assert_eq!(report.hits[0].description, "Long description");
    assert_eq!(report.hits[0].references, ["https://example.com/advisory"]);
    assert!(report.hits[0].detailed);
    assert!(!report.hits[1].detailed);
    assert!(report.partial);
    assert!(report.notes.contains(&"Read lockfiles".to_owned()));
    assert!(report.notes.contains(&"One request failed".to_owned()));
    assert!(report.notes.iter().any(|note| note.contains("unavailable")));
}
