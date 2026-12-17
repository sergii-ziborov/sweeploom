use super::*;
use crate::test_dirs::Scratch;

fn cargo_lock(packages: &[(&str, &str)]) -> String {
    packages
        .iter()
        .map(|(name, version)| {
            format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n")
        })
        .collect()
}

fn pins(count: usize, prefix: &str) -> String {
    (0..count)
        .map(|i| format!("{prefix}{i}==1.0.0\n"))
        .collect()
}

#[test]
fn reads_every_folder_and_maps_a_shared_package_to_both() {
    let scratch = Scratch::new("many");
    let a = scratch.project(
        "a",
        &[(
            "Cargo.lock",
            &cargo_lock(&[("serde", "1.0.219"), ("only-a", "1.0.0")]),
        )],
    );
    let b = scratch.project(
        "b",
        &[
            ("package-lock.json", r#"{"packages":{"node_modules/left-pad":{"version":"1.3.0","resolved":"https://registry.npmjs.org/left-pad/-/left-pad-1.3.0.tgz"}}}"#),
            ("Cargo.lock", &cargo_lock(&[("serde", "1.0.219")])),
        ],
    );
    let many = collect(&[a.clone(), b.clone()]).unwrap();
    let names: Vec<_> = many.packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert_eq!(names, ["serde", "only-a", "left-pad"]);
    assert_eq!(many.used_in[0], [a.clone(), b.clone()]);
    assert_eq!(many.used_in[1], [a]);
    assert_eq!(many.used_in[2], [b]);
    assert_eq!(many.notes[0], "Read 3 lockfiles in 2 of 2 folders");
    assert!(!many.cut);
}

#[test]
fn a_folder_that_is_gone_is_a_note_and_a_single_missing_folder_is_an_error() {
    let scratch = Scratch::new("gone");
    let a = scratch.project("a", &[("Cargo.lock", &cargo_lock(&[("serde", "1.0.219")]))]);
    let gone = scratch.path().join("gone");
    let many = collect(&[gone.clone(), a]).unwrap();
    assert_eq!(many.packages.len(), 1);
    assert!(
        many.notes
            .iter()
            .any(|note| note == "gone is unavailable and was skipped.")
    );
    assert!(collect(&[gone]).is_err());
    assert!(collect(&[]).is_err());
}

#[test]
fn one_project_keeps_the_single_folder_wording_and_the_choose_hint() {
    let scratch = Scratch::new("single");
    let a = scratch.project("a", &[("requirements.txt", "requests==2.30.0\n")]);
    let empty = scratch.project("empty", &[("README.md", "")]);
    assert_eq!(collect(&[a]).unwrap().notes[0], "Read requirements.txt");
    assert!(collect(&[empty]).unwrap().notes[0].starts_with("Choose a project"));
}

#[test]
fn the_same_folder_twice_counts_once() {
    let scratch = Scratch::new("dup");
    let a = scratch.project("a", &[("requirements.txt", "requests==2.30.0\n")]);
    let many = collect(&[a.clone(), a.clone()]).unwrap();
    assert_eq!(many.used_in, [[a]]);
}

#[test]
fn a_bad_lockfile_in_one_project_does_not_stop_the_others() {
    let scratch = Scratch::new("bad");
    let bad = scratch.project("bad", &[("Cargo.lock", "this is = not [ toml")]);
    let good = scratch.project("good", &[("requirements.txt", "requests==2.30.0\n")]);
    let many = collect(&[bad, good]).unwrap();
    assert_eq!(many.packages.len(), 1);
    assert!(
        many.notes
            .iter()
            .any(|note| note.starts_with("bad: Some entries in Cargo.lock were skipped"))
    );
}

#[test]
fn the_package_cap_is_shared_fairly_between_projects() {
    let scratch = Scratch::new("fair");
    let big = scratch.project("big", &[("requirements.txt", &pins(50, "big"))]);
    let small = scratch.project("small", &[("requirements.txt", &pins(3, "small"))]);
    let many = collect_with(&[big.clone(), small.clone()], 10).unwrap();
    assert_eq!(many.packages.len(), 10);
    let from_small = many.used_in.iter().filter(|used| used[0] == small).count();
    assert_eq!(from_small, 3, "the small project is fully covered");
    assert!(many.cut);
    let note = many.notes.last().unwrap();
    assert!(note.starts_with("Stopped after 10 distinct packages"));
    assert!(note.contains("big"));
    assert!(!note.contains("small"));
}

#[test]
fn a_shared_package_costs_nothing_against_the_cap() {
    let scratch = Scratch::new("shared");
    let a = scratch.project("a", &[("requirements.txt", &pins(5, "pkg"))]);
    let b = scratch.project("b", &[("requirements.txt", &pins(5, "pkg"))]);
    let many = collect_with(&[a, b], 5).unwrap();
    assert_eq!(many.packages.len(), 5);
    assert!(!many.cut);
    assert!(many.used_in.iter().all(|used| used.len() == 2));
}

#[test]
fn per_project_notes_are_capped() {
    let scratch = Scratch::new("notes");
    let roots: Vec<_> = (0..30)
        .map(|i| scratch.project(&format!("p{i:02}"), &[("Cargo.lock", "not toml [")]))
        .collect();
    let many = collect(&roots).unwrap();
    assert!(many.notes.len() <= 15, "{} notes", many.notes.len());
    assert!(
        many.notes
            .iter()
            .any(|note| note.ends_with("more notes were left out."))
    );
}
