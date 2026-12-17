//! Members of a project, the file allow-list, and cloud-only files.

use super::tests::{pairs, read};
use super::*;
use crate::test_dirs::Scratch;

fn cargo_lock(name: &str) -> String {
    format!(
        "[[package]]\nname = \"{name}\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
    )
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const NPM: &str = r#"{"packages":{"node_modules/left-pad":{"version":"1.3.0","resolved":"https://registry.npmjs.org/left-pad/-/left-pad-1.3.0.tgz"}}}"#;

#[test]
fn members_are_read_and_named_by_their_path_below_the_project() {
    let scratch = Scratch::new("members");
    let root = scratch.project("mono", &[("Cargo.lock", &cargo_lock("serde"))]);
    write(&root, "frontend/package-lock.json", NPM);
    write(&root, "crates/core/Cargo.lock", &cargo_lock("anyhow"));
    let found = read(&root);
    assert_eq!(
        pairs(&found.packages),
        ["anyhow 1.0.0", "left-pad 1.3.0", "serde 1.0.0"]
    );
    let mut files = found.files.clone();
    files.sort();
    assert_eq!(
        files,
        [
            "Cargo.lock",
            "crates/core/Cargo.lock",
            "frontend/package-lock.json"
        ]
    );
    let source = |name: &str| {
        found
            .packages
            .iter()
            .find(|pkg| pkg.name == name)
            .unwrap()
            .source
            .clone()
    };
    assert_eq!(source("serde"), "Cargo.lock");
    assert_eq!(source("left-pad"), "frontend/package-lock.json");
    assert_eq!(source("anyhow"), "crates/core/Cargo.lock");
}

#[test]
fn a_note_about_a_member_file_names_its_path() {
    let scratch = Scratch::new("member-notes");
    let root = scratch.project("mono", &[]);
    write(&root, "web/package-lock.json", "not json");
    write(&root, "web/yarn.lock", &format!("{}\n", "x".repeat(10)));
    let big = std::fs::File::create(root.join("web").join("Cargo.lock")).unwrap();
    big.set_len(MAX_BYTES + 1).unwrap();
    let found = read(&root);
    assert!(found.packages.is_empty());
    let mut notes = found.notes.clone();
    notes.sort();
    assert_eq!(
        notes,
        [
            "Some entries in web/package-lock.json were skipped. Check compatible lockfiles and use exact versions.",
            "Some entries in web/yarn.lock were skipped. Check compatible lockfiles and use exact versions.",
            "web/Cargo.lock is larger than 12 MiB and was not read.",
        ]
    );
}

const MAX_BYTES: u64 = 12 * 1024 * 1024;

#[test]
fn generated_dependency_hidden_and_cache_folders_are_not_entered() {
    let scratch = Scratch::new("skipped");
    let root = scratch.project("app", &[]);
    for dir in [
        "node_modules/dep",
        "target/debug",
        "vendor/pkg",
        ".git/modules/x",
        ".venv/lib",
        "venv",
        "dist",
        "Build",
        "__pycache__",
    ] {
        write(&root, &format!("{dir}/Cargo.lock"), &cargo_lock("hidden"));
    }
    write(&root, "packages/web/Cargo.lock", &cargo_lock("shown"));
    let found = read(&root);
    assert_eq!(pairs(&found.packages), ["shown 1.0.0"]);
    assert_eq!(found.files, ["packages/web/Cargo.lock"]);
}

#[test]
fn members_are_found_six_folders_down_and_no_deeper() {
    let scratch = Scratch::new("depth");
    let root = scratch.project("app", &[]);
    write(&root, "a/b/c/d/e/f/Cargo.lock", &cargo_lock("six"));
    write(&root, "a/b/c/d/e/f/g/Cargo.lock", &cargo_lock("seven"));
    let found = read(&root);
    assert_eq!(pairs(&found.packages), ["six 1.0.0"]);
}

#[test]
fn another_root_of_the_same_check_is_left_to_its_own_read() {
    let scratch = Scratch::new("claimed");
    let outer = scratch.project("outer", &[("Cargo.lock", &cargo_lock("outer-dep"))]);
    write(&outer, "inner/Cargo.lock", &cargo_lock("inner-dep"));
    write(&outer, "inner/deeper/Cargo.lock", &cargo_lock("deeper-dep"));
    write(&outer, "member/Cargo.lock", &cargo_lock("member-dep"));
    let claimed = HashSet::from([outer.join("inner")]);
    let found = read_root(&outer, &ProjectOptions::default(), &claimed);
    assert_eq!(
        pairs(&found.packages),
        ["member-dep 1.0.0", "outer-dep 1.0.0"]
    );
    let alone = read(&outer.join("inner"));
    assert_eq!(
        pairs(&alone.packages),
        ["deeper-dep 1.0.0", "inner-dep 1.0.0"]
    );
}

#[test]
fn a_walk_stops_at_its_folder_budget_with_a_note() {
    let scratch = Scratch::new("budget");
    let root = scratch.project("app", &[]);
    for index in 0..10 {
        write(
            &root,
            &format!("m{index:02}/Cargo.lock"),
            &cargo_lock(&format!("dep{index}")),
        );
    }
    let (dirs, cut) = walk::lock_dirs_within(&root, &HashSet::new(), 4);
    assert_eq!(
        dirs.len(),
        3,
        "the project folder lists none, three members are read"
    );
    assert_eq!(
        cut.as_deref(),
        Some("Looked in the first 4 folders of this project for lockfiles only.")
    );
    let (dirs, cut) = walk::lock_dirs(&root, &HashSet::new());
    assert_eq!(dirs.len(), 10);
    assert!(cut.is_none());
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_not_entered() {
    let scratch = Scratch::new("linked");
    let root = scratch.project("app", &[]);
    let outside = scratch.project("elsewhere", &[("Cargo.lock", &cargo_lock("outside"))]);
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    assert!(read(&root).packages.is_empty());
}

#[test]
fn cloud_only_attribute_bits_are_recognised() {
    // RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN, OFFLINE.
    for attributes in [0x0040_0000, 0x0004_0000, 0x0000_1000, 0x0040_0020] {
        assert!(read::cloud_only(attributes), "{attributes:#x}");
    }
    // NORMAL, ARCHIVE, DIRECTORY, HIDDEN | READONLY, REPARSE_POINT.
    for attributes in [0, 0x80, 0x20, 0x10, 0x3, 0x400] {
        assert!(!read::cloud_only(attributes), "{attributes:#x}");
    }
}

#[test]
fn an_ordinary_file_is_not_a_cloud_placeholder() {
    let scratch = Scratch::new("local");
    let root = scratch.project("app", &[("Cargo.lock", &cargo_lock("serde"))]);
    let metadata = std::fs::symlink_metadata(root.join("Cargo.lock")).unwrap();
    assert!(!read::is_placeholder(&metadata));
    assert_eq!(read(&root).packages.len(), 1);
}

/// File names whose contents must never be read, whatever the folder holds.
const SECRET_NAMES: [&str; 14] = [
    "id_rsa",
    "id_ed25519",
    "id_ecdsa.pub",
    "server.pem",
    "tls.key",
    "client.p12",
    "client.pfx",
    "vault.kdbx",
    ".env",
    ".npmrc",
    ".pypirc",
    "credentials",
    "secrets.json",
    "Cargo.lock.bak",
];

#[test]
fn the_allow_list_names_no_secret_file() {
    for name in LOCKFILE_NAMES {
        let lower = name.to_ascii_lowercase();
        for bad in [
            ".pem", ".key", ".p12", ".pfx", ".kdbx", ".env", ".rc", ".pub",
        ] {
            assert!(!lower.ends_with(bad), "{name}");
        }
        assert!(
            !lower.starts_with("id_") && !lower.starts_with('.'),
            "{name}"
        );
        assert!(
            !lower.contains("secret") && !lower.contains("credential"),
            "{name}"
        );
        assert!(is_listed(name));
    }
    for name in SECRET_NAMES {
        assert!(!is_listed(name), "{name}");
    }
}

#[test]
fn a_secret_file_is_refused_even_when_it_is_in_the_folder() {
    let scratch = Scratch::new("secrets");
    let files: Vec<(&str, &str)> = SECRET_NAMES
        .iter()
        .map(|name| (*name, "TOP-SECRET"))
        .collect();
    let root = scratch.project("app", &files);
    for name in SECRET_NAMES {
        assert!(
            matches!(read::open(&root, name, name), read::Opened::Refused),
            "{name} was opened"
        );
    }
    write(&root, "Cargo.lock", &cargo_lock("serde"));
    let found = read(&root);
    assert_eq!(found.files, ["Cargo.lock"]);
    assert!(found.notes.is_empty(), "{:?}", found.notes);
    assert!(!format!("{:?}", found.packages).contains("TOP-SECRET"));
}

#[test]
fn only_allow_listed_names_ever_reach_the_parsers() {
    let scratch = Scratch::new("listed-only");
    let root = scratch.project("app", &[("requirements.txt", "requests==2.30.0\n")]);
    for name in [
        "requirements-dev.txt",
        "requirements.txt.bak",
        "Cargo.toml",
        "go.mod",
    ] {
        write(&root, name, "evil==9.9.9\n");
    }
    let found = read(&root);
    assert_eq!(pairs(&found.packages), ["requests 2.30.0"]);
}
