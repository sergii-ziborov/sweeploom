use super::*;
use crate::test_dirs::Scratch;

pub(super) fn names(packages: &[Package]) -> Vec<&str> {
    packages.iter().map(|pkg| pkg.name.as_str()).collect()
}

/// `name version` of each package, sorted, so a test does not depend on file order.
pub(super) fn pairs(packages: &[Package]) -> Vec<String> {
    let mut all: Vec<String> = packages
        .iter()
        .map(|pkg| format!("{} {}", pkg.name, pkg.version))
        .collect();
    all.sort();
    all
}

/// Run one parser and return what it found and noted.
pub(super) fn run(
    parse: impl Fn(&str, &mut Vec<Package>, &mut Vec<String>) -> bool,
    text: &str,
) -> (Vec<Package>, Vec<String>, bool) {
    let (mut packages, mut notes) = (Vec::new(), Vec::new());
    let complete = parse(text, &mut packages, &mut notes);
    (packages, notes, complete)
}

/// Read one project folder with the default options and nothing claimed.
pub(super) fn read(root: &Path) -> Lockfiles {
    read_root(root, &ProjectOptions::default(), &HashSet::new())
}

fn npm_of(text: &str) -> (Vec<Package>, Vec<String>) {
    let (mut packages, mut notes) = (Vec::new(), Vec::new());
    assert!(npm::collect(
        "package-lock.json",
        text,
        &mut packages,
        &mut notes
    ));
    (packages, notes)
}

#[test]
fn collects_registry_packages_from_cargo_and_npm() {
    let mut packages = Vec::new();
    assert!(cargo(
        r#"
[[package]]
name = "workspace-member"
version = "0.1.0"
[[package]]
name = "serde"
version = "1.0.219"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "internal"
version = "1.0.0"
source = "registry+https://private.example/index"
"#,
        &mut packages
    ));
    let public = "https://registry.npmjs.org/";
    let (npm_v2, _) = npm_of(&format!(
        r#"{{"packages":{{"":{{"version":"0.0.1"}},"node_modules/@scope/a":{{"version":"1.2.3","resolved":"{public}@scope/a/-/a-1.2.3.tgz"}},"node_modules/@scope/a/node_modules/b":{{"version":"2.3.4","resolved":"{public}b/-/b-2.3.4.tgz"}},"node_modules/local":{{"version":"1.0.0","link":true}}}}}}"#
    ));
    let (npm_v1, _) = npm_of(&format!(
        r#"{{"dependencies":{{"c":{{"version":"1.0.0","resolved":"{public}c/-/c-1.0.0.tgz","dependencies":{{"d":{{"version":"2.0.0","resolved":"{public}d/-/d-2.0.0.tgz"}}}}}}}}}}"#
    ));
    packages.extend(npm_v2);
    packages.extend(npm_v1);
    assert_eq!(names(&packages), ["serde", "@scope/a", "b", "c", "d"]);
}

#[test]
fn npm_entries_without_an_npmjs_source_are_skipped_with_a_note() {
    let (packages, notes) = npm_of(
        r#"{"packages":{
        "node_modules/public":{"version":"1.0.0","resolved":"https://registry.npmjs.org/public/-/public-1.0.0.tgz"},
        "node_modules/bundled":{"version":"1.0.0"},
        "node_modules/@acme/secret":{"version":"3.0.0","resolved":"https://npm.acme.example/@acme/secret/-/secret-3.0.0.tgz"},
        "node_modules/lookalike":{"version":"1.0.0","resolved":"https://registry.npmjs.org.evil.example/x.tgz"},
        "node_modules/ws":{"version":"1.0.0","resolved":"packages/ws","link":true}}}"#,
    );
    assert_eq!(names(&packages), ["public"]);
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0],
        "package-lock.json entries without a registry.npmjs.org source were not sent: 3."
    );
    let (legacy, notes) = npm_of(r#"{"dependencies":{"old":{"version":"1.0.0"}}}"#);
    assert!(legacy.is_empty());
    assert_eq!(notes.len(), 1);
}

#[test]
fn composer_sends_only_packagist_and_github_sources() {
    let doc = r#"{"packages":[
        {"name":"guzzlehttp/guzzle","version":"v7.4.0","source":{"url":"https://github.com/guzzle/guzzle.git"},"dist":{"url":"https://api.github.com/repos/guzzle/guzzle/zipball/abc"}},
        {"name":"acme/internal","version":"1.0.0","source":{"url":"https://git.acme.example/acme/internal.git"},"dist":{"url":"https://git.acme.example/zip/1"}},
        {"name":"acme/mixed","version":"1.0.0","source":{"url":"https://github.com/acme/mixed.git"},"dist":{"url":"https://satis.acme.example/mixed.zip"}},
        {"name":"acme/nourl","version":"1.0.0"},
        {"name":"acme/path","version":"1.0.0","dist":{"type":"path","url":"../path"}},
        {"name":"acme/ssh","version":"1.0.0","source":{"url":"git@github.com:acme/ssh.git"}}
    ],"packages-dev":[
        {"name":"vendor/tool","version":"v1.2.3","dist":{"url":"https://repo.packagist.org/vendor/tool-1.2.3.zip"}},
        {"name":"phpunit/phpunit","version":"10.0.0","dist":{"url":"https://user:token@github.com/x"}}
    ]}"#;
    let (mut packages, mut notes) = (Vec::new(), Vec::new());
    assert!(other::composer(doc, &mut packages, &mut notes));
    assert_eq!(
        names(&packages),
        [
            "guzzlehttp/guzzle",
            "acme/ssh",
            "vendor/tool",
            "phpunit/phpunit"
        ]
    );
    assert_eq!(packages[0].version, "7.4.0");
    assert!(notes[0].starts_with("composer.lock packages whose dist or source"));
    assert!(notes[0].ends_with("were not sent: 4."));
}

#[test]
fn hosts_are_read_without_user_info_or_port() {
    assert_eq!(
        other::host_of("https://u:p@GitHub.com:443/a/b"),
        Some("github.com".into())
    );
    assert_eq!(
        other::host_of("git@github.com:a/b.git"),
        Some("github.com".into())
    );
    assert_eq!(other::host_of("../local"), None);
    assert_eq!(other::host_of("file:///tmp/x"), None);
    assert_eq!(
        other::host_of("https://github.com.evil.example/x"),
        Some("github.com.evil.example".into())
    );
}

fn requirements_of(text: &str) -> (Vec<Package>, Vec<String>, bool) {
    let (mut packages, mut notes) = (Vec::new(), Vec::new());
    let complete = other::requirements(text, &mut packages, &mut notes);
    (packages, notes, complete)
}

#[test]
fn collects_exact_python_requirements() {
    let (packages, notes, complete) =
        requirements_of("Requests==2.30.0 # pinned\nfoo>=3\nbar==1.*");
    assert!(!complete && notes.is_empty());
    assert_eq!(names(&packages), ["requests"]);
    assert_eq!(packages[0].version, "2.30.0");
}

#[test]
fn requirements_with_a_private_index_are_skipped_with_a_note() {
    for header in [
        "--index-url https://pypi.acme.example/simple",
        "--index-url=https://pypi.acme.example/simple",
        "-i https://pypi.acme.example/simple",
        "-ihttps://pypi.acme.example/simple",
        "--extra-index-url https://user:pw@pypi.acme.example/simple",
        "--index-url",
        "--no-index",
    ] {
        let (packages, notes, _) = requirements_of(&format!("{header}\nacme-core==1.2.3\n"));
        assert!(packages.is_empty(), "{header}");
        assert_eq!(notes.len(), 1, "{header}");
        assert!(!notes[0].contains("pw"), "no credentials in {}", notes[0]);
    }
    for header in [
        "--index-url https://pypi.org/simple",
        "--extra-index-url=https://pypi.org/simple/",
        "--isolated",
        "--index-urlx https://other.example",
    ] {
        let (packages, notes, _) = requirements_of(&format!("{header}\nrequests==2.30.0\n"));
        assert_eq!(packages.len(), 1, "{header}");
        assert!(notes.is_empty(), "{header}");
    }
}

#[test]
fn oversize_lockfile_is_a_note_and_the_others_are_still_read() {
    let scratch = Scratch::new("oversize");
    let root = scratch.project("app", &[("requirements.txt", "requests==2.30.0\n")]);
    let big = std::fs::File::create(root.join("package-lock.json")).unwrap();
    big.set_len(read::MAX_FILE_BYTES + 1).unwrap();
    let read = read(&root);
    assert_eq!(names(&read.packages), ["requests"]);
    assert_eq!(read.files, ["requirements.txt"]);
    assert_eq!(
        read.notes,
        ["package-lock.json is larger than 12 MiB and was not read."]
    );
}

#[test]
fn a_directory_named_like_a_lockfile_is_a_note_not_an_error() {
    let scratch = Scratch::new("notfile");
    let root = scratch.project(
        "app",
        &[(
            "Cargo.lock",
            "[[package]]\nname = \"app\"\nversion = \"1.0.0\"\n",
        )],
    );
    std::fs::create_dir(root.join("composer.lock")).unwrap();
    let read = read(&root);
    assert!(read.packages.is_empty());
    assert_eq!(
        read.notes,
        ["composer.lock is not a regular file and was not read."]
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_lockfile_is_a_note_and_is_not_followed() {
    let scratch = Scratch::new("symlink");
    let root = scratch.project("app", &[("requirements.txt", "requests==2.30.0\n")]);
    let outside = scratch.project("elsewhere", &[("real.lock", "")]);
    std::os::unix::fs::symlink(outside.join("real.lock"), root.join("Cargo.lock")).unwrap();
    let read = read(&root);
    assert_eq!(names(&read.packages), ["requests"]);
    assert_eq!(
        read.notes,
        ["Cargo.lock is a symbolic link and was not followed."]
    );
}

#[test]
fn has_lockfile_sees_only_the_names_that_are_read() {
    let scratch = Scratch::new("has");
    let with = scratch.project("a", &[("Cargo.lock", "")]);
    let without = scratch.project("b", &[("Cargo.toml", ""), ("pubspec.lock", "")]);
    assert!(has_lockfile(&with));
    assert!(!has_lockfile(&without));
}

/// The registry's walk reports lockfile signatures for exactly the files read here (and more).
/// A name added here without being added to `sweeploom_storage::LOCKFILE_NAMES` fails here.
#[test]
fn every_lockfile_read_here_is_one_the_walk_reports() {
    for name in LOCKFILE_NAMES {
        assert!(sweeploom_storage::is_lockfile_name(name), "{name}");
    }
}

/// The walk may report lockfiles this crate does not read yet, and nothing else.
#[test]
fn the_walk_reports_nothing_that_is_not_read_here_except_the_phase_two_lockfiles() {
    let not_yet = ["pubspec.lock", "mix.lock", "Package.resolved"];
    for name in sweeploom_storage::LOCKFILE_NAMES {
        assert!(
            is_listed(name) || not_yet.contains(name),
            "{name} is tracked by the registry but not read by the advisory check"
        );
    }
}
