//! go.sum (off unless enabled), Gemfile.lock, packages.lock.json and
//! gradle.lockfile. One fixture per format.

use super::tests::{pairs, read, run};
use super::*;
use crate::test_dirs::Scratch;

const GO_SUM: &str = include_str!("fixtures/go.sum.txt");
const GEMFILE: &str = include_str!("fixtures/gemfile.txt");
const NUGET: &str = include_str!("fixtures/nuget.json");
const GRADLE: &str = include_str!("fixtures/gradle.txt");

fn go_of(text: &str, private: &str) -> (Vec<Package>, Vec<String>) {
    let patterns = go::patterns(private);
    let (packages, notes, _) = run(|t, out, notes| go::collect(t, &patterns, out, notes), text);
    (packages, notes)
}

#[test]
fn go_sum_skips_private_prefixes_go_mod_lines_and_names_with_no_domain() {
    let (packages, notes) = go_of(GO_SUM, "github.com/acme, git.corp.example");
    assert_eq!(
        pairs(&packages),
        [
            "github.com/acmewidgets/public 2.0.0",
            "github.com/gin-gonic/gin 1.9.1",
            "golang.org/x/net 0.0.0-20210405180319-a5a99cb37ef4"
        ]
    );
    assert!(packages.iter().all(|pkg| pkg.ecosystem == "Go"));
    assert_eq!(
        notes,
        [
            "go.sum modules under a private prefix, or with no public host name, were not sent: 3 of 6."
        ]
    );
}

#[test]
fn go_private_patterns_match_whole_path_elements() {
    for (pattern, module, private) in [
        ("github.com/acme", "github.com/acme/x/y", true),
        ("github.com/acme", "github.com/acme", true),
        ("github.com/acme", "github.com/acmewidgets/x", false),
        ("*.corp.example", "git.corp.example/team/lib", true),
        ("*.corp.example", "corp.example/lib", false),
        ("github.com/*/internal", "github.com/any/internal/v2", true),
        ("github.com/a?me", "github.com/acme/x", true),
        ("github.com/acme/private", "github.com/acme/public", false),
    ] {
        let (packages, _) = go_of(&format!("{module} v1.0.0 h1:x=\n"), pattern);
        assert_eq!(packages.is_empty(), private, "{pattern} vs {module}");
    }
}

#[test]
fn go_is_off_until_private_prefixes_are_set() {
    assert_eq!(ProjectOptions::default().go_private, None);
    assert_eq!(ProjectOptions::with_go_private("  , \n").go_private, None);
    let on = ProjectOptions::with_go_private("github.com/acme, git.corp.example\n*.lan");
    assert_eq!(
        on.go_private.as_deref(),
        Some(
            &[
                "github.com/acme".into(),
                "git.corp.example".into(),
                "*.lan".into()
            ][..]
        )
    );
    let scratch = Scratch::new("go-off");
    let root = scratch.project("svc", &[("go.sum", GO_SUM)]);
    let off = read(&root);
    assert!(off.packages.is_empty() && off.files.is_empty());
    assert_eq!(off.notes.len(), 1);
    assert!(
        off.notes[0].starts_with("go.sum was not read"),
        "{:?}",
        off.notes
    );
    let found = read_root(&root, &on, &HashSet::new());
    assert_eq!(found.packages.len(), 3);
    assert_eq!(found.files, ["go.sum"]);
}

#[test]
fn gemfile_lock_sends_rubygems_org_sections_only() {
    let (packages, notes, complete) = run(ruby::collect, GEMFILE);
    assert!(complete);
    assert_eq!(
        pairs(&packages),
        ["nokogiri 1.15.4", "racc 1.7.1", "rack 2.2.8"]
    );
    assert!(packages.iter().all(|pkg| pkg.ecosystem == "RubyGems"));
    assert_eq!(
        notes,
        ["Gemfile.lock gems from a source other than rubygems.org were not sent: 1."]
    );
    assert!(!run(ruby::collect, "nothing like a lockfile").2);
}

#[test]
fn nuget_lock_skips_project_references_and_has_no_source_filter() {
    let (packages, notes, complete) = run(build::nuget, NUGET);
    assert!(complete && notes.is_empty());
    assert_eq!(
        pairs(&packages),
        [
            "Newtonsoft.Json 13.0.3",
            "Newtonsoft.Json 13.0.3",
            "Serilog 3.1.1"
        ]
    );
    assert!(packages.iter().all(|pkg| pkg.ecosystem == "NuGet"));
    assert!(!run(build::nuget, "{\"version\":1}").2);
    assert!(!run(build::nuget, "not json").2);
}

#[test]
fn gradle_lockfile_skips_snapshots_ranges_and_comment_lines() {
    let (packages, _, complete) = run(build::gradle, GRADLE);
    assert!(!complete, "the line that is not a coordinate is reported");
    assert_eq!(
        pairs(&packages),
        [
            "com.google.guava:guava 32.1.2-jre",
            "org.junit.jupiter:junit-jupiter 5.10.0",
            "org.slf4j:slf4j-api 2.0.9"
        ]
    );
    assert!(packages.iter().all(|pkg| pkg.ecosystem == "Maven"));
    let (packages, _, complete) = run(build::gradle, "# only a comment\nempty=a,b\n");
    assert!(packages.is_empty() && complete);
}

#[test]
fn each_remaining_fixture_is_read_under_its_real_file_name() {
    let scratch = Scratch::new("misc-names");
    let all = [
        ("Gemfile.lock", GEMFILE, 3),
        ("packages.lock.json", NUGET, 3),
        ("gradle.lockfile", GRADLE, 3),
    ];
    for (name, text, count) in all {
        let root = scratch.project(&format!("p-{name}"), &[(name, text)]);
        let found = read(&root);
        assert_eq!(found.packages.len(), count, "{name}");
        assert_eq!(found.files, [name]);
        assert!(found.packages.iter().all(|pkg| pkg.source == name));
    }
}

#[test]
fn a_malformed_lockfile_is_a_note_and_the_next_one_is_still_read() {
    let scratch = Scratch::new("malformed");
    let root = scratch.project(
        "app",
        &[
            ("yarn.lock", "{ this is = not [ a lockfile"),
            ("pnpm-lock.yaml", "nothing: here"),
            ("bun.lock", "{ nope"),
            ("poetry.lock", "[[package"),
            ("Pipfile.lock", "["),
            ("Gemfile.lock", "garbage"),
            ("packages.lock.json", "{}"),
            ("requirements.txt", "requests==2.30.0\n"),
        ],
    );
    let found = read(&root);
    assert_eq!(pairs(&found.packages), ["requests 2.30.0"]);
    assert_eq!(found.files, ["requirements.txt"]);
    for name in [
        "yarn.lock",
        "pnpm-lock.yaml",
        "bun.lock",
        "poetry.lock",
        "Pipfile.lock",
        "Gemfile.lock",
        "packages.lock.json",
    ] {
        assert!(
            found
                .notes
                .iter()
                .any(|note| note == &format!("Some entries in {name} were skipped. Check compatible lockfiles and use exact versions.")),
            "{name}: {:?}",
            found.notes
        );
    }
}
