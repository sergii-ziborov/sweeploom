//! JavaScript lockfiles: yarn (classic and Berry), pnpm (three generations of
//! keys), bun.lock, and npm-shrinkwrap.json. One fixture per format.

use super::tests::{pairs, read, run};
use super::*;
use crate::test_dirs::Scratch;

const YARN_V1: &str = include_str!("fixtures/yarn-v1.lock");
const YARN_BERRY: &str = include_str!("fixtures/yarn-berry.lock");
const PNPM_V5: &str = include_str!("fixtures/pnpm-v5.yaml");
const PNPM_V6: &str = include_str!("fixtures/pnpm-v6.yaml");
const PNPM_V9: &str = include_str!("fixtures/pnpm-v9.yaml");
const BUN: &str = include_str!("fixtures/bun.jsonc");
const SHRINKWRAP: &str = include_str!("fixtures/shrinkwrap.json");

#[test]
fn yarn_classic_sends_only_yarnpkg_and_npmjs_tarballs() {
    let (packages, notes, complete) = run(yarn::collect, YARN_V1);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        ["@babel/code-frame 7.12.13", "left-pad 1.3.0", "ms 2.1.2"]
    );
    // A private host, a look-alike host, a file link, a git URL, and an alias.
    assert_eq!(
        notes,
        ["yarn.lock entries from another registry, or aliased, were not sent: 5."]
    );
}

#[test]
fn yarn_berry_skips_other_registries_aliases_workspaces_and_patches() {
    let (packages, notes, complete) = run(yarn::collect, YARN_BERRY);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        [
            "@babel/code-frame 7.12.13",
            "left-pad 1.3.0",
            "mirrored 1.0.0",
            "typescript 5.0.4"
        ]
    );
    // The private archive URL and the alias; the workspace and the patch are
    // not registry packages and are not counted.
    assert_eq!(
        notes,
        ["yarn.lock entries from another registry, or aliased, were not sent: 2."]
    );
}

#[test]
fn a_file_that_is_not_a_yarn_lockfile_is_incomplete_not_fatal() {
    for text in ["", "{\"json\": true}", "just words"] {
        let (packages, _, complete) = run(yarn::collect, text);
        assert!(packages.is_empty() && !complete, "{text:?}");
    }
    let empty = "# yarn lockfile v1\n\n";
    assert!(run(yarn::collect, empty).2);
}

#[test]
fn pnpm_v9_reads_the_packages_section_only() {
    let (packages, notes, complete) = run(pnpm::collect, PNPM_V9);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        [
            "@babel/core 7.24.0",
            "left-pad 1.3.0",
            "mirrored 1.0.0",
            "react-dom 18.2.0"
        ]
    );
    assert_eq!(
        notes,
        [
            "pnpm-lock.yaml entries from another registry, a git repository, or a folder were not sent: 1."
        ]
    );
}

#[test]
fn pnpm_v6_needs_the_default_registry_slash() {
    let (packages, notes, _) = run(pnpm::collect, PNPM_V6);
    assert_eq!(
        pairs(&packages),
        ["@babel/core 7.24.0", "left-pad 1.3.0", "react-dom 18.2.0"]
    );
    assert!(notes[0].ends_with("not sent: 2."), "{notes:?}");
}

#[test]
fn pnpm_v5_keys_are_name_slash_version_with_a_peer_suffix() {
    let (packages, notes, _) = run(pnpm::collect, PNPM_V5);
    assert_eq!(
        pairs(&packages),
        ["@babel/core 7.24.0", "left-pad 1.3.0", "react-dom 18.2.0"]
    );
    assert!(notes[0].ends_with("not sent: 2."), "{notes:?}");
}

#[test]
fn a_file_with_no_lockfile_version_is_not_a_pnpm_lockfile() {
    assert!(!run(pnpm::collect, "packages:\n  /a/1.0.0:\n").2);
    let (packages, notes, complete) = run(pnpm::collect, "lockfileVersion: '9.0'\n");
    assert!(complete && packages.is_empty() && notes.is_empty());
}

#[test]
fn bun_lock_accepts_comments_and_trailing_commas() {
    let (packages, notes, complete) = run(bun::collect, BUN);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        ["@babel/core 7.24.0", "left-pad 1.3.0", "ms 2.1.2"]
    );
    // The private registry, the alias, and the registry that is not npm.
    assert_eq!(
        notes,
        ["bun.lock entries from another registry were not sent: 3."]
    );
}

#[test]
fn comment_and_comma_stripping_leaves_strings_alone() {
    let text =
        "{\"url\": \"https://x.example//a\", /* gone */ \"a\": [1, 2,], // tail\n \"b\": \"x,]\",}";
    let doc: serde_json::Value = serde_json::from_str(&bun::plain_json(text)).unwrap();
    assert_eq!(doc["url"], "https://x.example//a");
    assert_eq!(doc["a"], serde_json::json!([1, 2]));
    assert_eq!(doc["b"], "x,]");
    assert!(!run(bun::collect, "{ not json").2);
}

#[test]
fn shrinkwrap_is_package_lock_under_another_name() {
    let scratch = Scratch::new("shrinkwrap");
    let root = scratch.project("app", &[("npm-shrinkwrap.json", SHRINKWRAP)]);
    let found = read(&root);
    assert_eq!(pairs(&found.packages), ["left-pad 1.3.0"]);
    assert_eq!(found.files, ["npm-shrinkwrap.json"]);
    assert_eq!(found.packages[0].source, "npm-shrinkwrap.json");
    assert_eq!(
        found.notes,
        ["npm-shrinkwrap.json entries without a registry.npmjs.org source were not sent: 1."]
    );
}

#[test]
fn each_javascript_fixture_is_read_under_its_real_file_name() {
    let scratch = Scratch::new("js-names");
    let all = [
        ("yarn.lock", YARN_V1, 3),
        ("pnpm-lock.yaml", PNPM_V9, 4),
        ("bun.lock", BUN, 3),
    ];
    for (name, text, count) in all {
        let root = scratch.project(&format!("p-{name}"), &[(name, text)]);
        let found = read(&root);
        assert_eq!(found.packages.len(), count, "{name}");
        assert_eq!(found.files, [name]);
        assert!(found.packages.iter().all(|pkg| pkg.source == name));
        assert!(
            found.notes.iter().all(|note| note.starts_with(name)),
            "{name}: {:?}",
            found.notes
        );
    }
}
