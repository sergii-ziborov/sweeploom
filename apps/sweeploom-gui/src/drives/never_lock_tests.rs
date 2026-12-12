//! The never-lock grep test (C.3). It reads the workspace sources and checks that the call that
//! locks the PC can be reached from exactly one place, and from no test.
//!
//! The needles are built from pieces so this file does not contain them itself.

use std::fs;
use std::path::{Path, PathBuf};

fn workspace() -> PathBuf {
    // apps/sweeploom-gui -> the workspace root, without ..  components in the paths.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .unwrap_or(manifest)
        .to_path_buf()
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != ".git" && name != "node_modules" {
                walk(&path, found);
            }
        } else {
            found.push(path);
        }
    }
}

fn sources() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for top in ["apps", "crates"] {
        walk(&workspace().join(top), &mut all);
    }
    all
}

fn containing(files: &[PathBuf], extension: &str, needle: &str) -> Vec<String> {
    let mut hits: Vec<String> = files
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == extension))
        .filter(|path| fs::read_to_string(path).is_ok_and(|text| text.contains(needle)))
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .collect();
    hits.sort();
    hits
}

fn tail(hits: &[String]) -> Vec<&str> {
    hits.iter()
        .map(|path| {
            let at = path.rfind("/apps/").or_else(|| path.rfind("/crates/"));
            at.map_or(path.as_str(), |at| &path[at + 1..])
        })
        .collect()
}

#[test]
fn the_lock_call_appears_only_in_the_devices_lock_file_and_the_real_locker() {
    let call = concat!("lock_workstation", "(");
    let hits = containing(&sources(), "rs", call);
    assert_eq!(
        tail(&hits),
        vec![
            "apps/sweeploom-gui/src/drives/locker.rs",
            "crates/sweeploom-devices/src/lock.rs"
        ],
        "only these two files may call the lock"
    );
}

#[test]
fn the_real_locker_is_named_only_in_its_own_file_and_the_guard_and_never_next_to_a_test() {
    let name = concat!("Real", "Locker");
    let marker = concat!("#[te", "st]");
    let hits = containing(&sources(), "rs", name);
    for path in tail(&hits) {
        assert!(
            [
                "apps/sweeploom-gui/src/drives/locker.rs",
                "apps/sweeploom-gui/src/drives/guard.rs"
            ]
            .contains(&path),
            "{path} names the real locker"
        );
        let text = fs::read_to_string(workspace().join(path)).unwrap();
        assert!(!text.contains(marker), "{path} holds a unit test");
    }
    assert!(
        !hits.is_empty(),
        "the real locker exists and the grep works"
    );
}

#[test]
fn no_integration_test_names_the_lock_feature_or_the_lock_call() {
    let feature = concat!("real", "-lock");
    let call = concat!("lock_", "workstation");
    let mut tests: Vec<PathBuf> = Vec::new();
    for top in ["apps", "crates"] {
        let mut all = Vec::new();
        walk(&workspace().join(top), &mut all);
        tests.extend(
            all.into_iter()
                .filter(|path| path.components().any(|part| part.as_os_str() == "tests")),
        );
    }
    for path in tests {
        let text = fs::read_to_string(&path).unwrap_or_default();
        assert!(
            !text.contains(feature) && !text.contains(call),
            "{} names the lock",
            path.display()
        );
    }
}

#[test]
fn the_lock_feature_is_off_by_default_and_only_the_gui_turns_it_on() {
    let devices = fs::read_to_string(
        workspace()
            .join("crates")
            .join("sweeploom-devices")
            .join("Cargo.toml"),
    )
    .unwrap();
    assert!(devices.contains("default = []"));
    let feature = concat!("real", "-lock");
    let mut users = containing(&sources(), "toml", feature);
    users.sort();
    assert_eq!(
        tail(&users),
        vec![
            "apps/sweeploom-gui/Cargo.toml",
            "crates/sweeploom-devices/Cargo.toml"
        ]
    );
}
