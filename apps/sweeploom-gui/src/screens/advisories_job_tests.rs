//! Folder expansion and "Used in" labels. Nothing here reaches OSV.

use std::cell::Cell;
use std::fs;

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "sweeploom-advisories-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(sweeploom_storage::canonical_path(&dir))
    }

    fn project(&self, rel: &str, files: &[&str]) -> PathBuf {
        let dir = self.0.join(rel);
        fs::create_dir_all(&dir).unwrap();
        for file in files {
            fs::write(dir.join(file), "").unwrap();
        }
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn locations(scratch: &Scratch, cache: bool) -> sweeploom_platform::UserLocations {
    sweeploom_platform::UserLocations {
        home: scratch.0.clone(),
        downloads: None,
        temp: scratch.0.join("tmp"),
        cache: cache.then(|| scratch.0.join("cache")),
        app_config: scratch.0.join("config"),
        app_data: scratch.0.join("data"),
    }
}

#[test]
fn the_osv_cache_uses_the_platform_cache_or_app_data() {
    let scratch = Scratch::new("cache-path");
    assert_eq!(
        cache_path(&locations(&scratch, true)),
        scratch.0.join("cache/sweeploom/osv.json")
    );
    assert_eq!(
        cache_path(&locations(&scratch, false)),
        scratch.0.join("data/osv.json")
    );
}

#[test]
fn a_cache_save_failure_is_a_report_note_not_a_failed_check() {
    let scratch = Scratch::new("cache-save");
    let folder = scratch.project("empty", &["notes.txt"]);
    let mut locations = locations(&scratch, false);
    locations.app_data = folder.join("not-a-directory");
    fs::write(&locations.app_data, "file").unwrap();

    let report = run(&folder, &locations).unwrap();

    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("Could not save the OSV cache"))
    );
}

#[test]
fn a_folder_of_repos_expands_to_the_projects_inside() {
    let scratch = Scratch::new("expand");
    let a = scratch.project("repos/a", &["Cargo.toml", "Cargo.lock"]);
    let b = scratch.project("repos/b", &["package.json", "package-lock.json"]);
    scratch.project("repos/notes", &["todo.txt"]);
    let roots = project_roots(&scratch.0.join("repos"), &discover);
    assert_eq!(roots, [a, b]);
}

#[test]
fn a_project_is_checked_together_with_nested_projects() {
    let scratch = Scratch::new("nested");
    let locked = scratch.project("locked", &["Cargo.lock"]);
    let locked_inner =
        sweeploom_storage::canonical_path(&scratch.project("locked/inner", &["Cargo.toml"]));
    let marked = scratch.project("marked", &[".git"]);
    let marked_inner =
        sweeploom_storage::canonical_path(&scratch.project("marked/inner", &["Cargo.toml"]));
    let calls = Cell::new(0);
    let spy = |dir: &Path| {
        calls.set(calls.get() + 1);
        discover(dir)
    };
    assert_eq!(project_roots(&locked, &spy), vec![locked, locked_inner]);
    assert_eq!(project_roots(&marked, &spy), vec![marked, marked_inner]);
    assert_eq!(calls.get(), 2, "each selected folder is discovered once");
}

#[test]
fn a_folder_with_no_project_inside_falls_back_to_itself() {
    let scratch = Scratch::new("empty");
    let folder = scratch.project("plain", &["notes.txt"]);
    assert_eq!(
        project_roots(&folder, &discover),
        std::slice::from_ref(&folder)
    );
}

#[test]
fn used_in_names_folders_relative_to_the_chosen_one() {
    let base = PathBuf::from("/work/repos");
    let projects = [
        base.join("repoA"),
        base.join("repoB/services/api"),
        PathBuf::from("/elsewhere/repoC"),
    ];
    assert_eq!(
        used_in(&projects, &base),
        "repoA, repoB/services/api, repoC"
    );
    assert_eq!(used_in(std::slice::from_ref(&base), &base), "repos");
}

#[test]
fn used_in_counts_the_rest_after_eight() {
    let base = PathBuf::from("/work");
    let projects: Vec<_> = (0..11).map(|i| base.join(format!("r{i}"))).collect();
    let text = used_in(&projects, &base);
    assert!(text.starts_with("r0, r1"));
    assert!(text.ends_with("r7, and 3 more"));
}
