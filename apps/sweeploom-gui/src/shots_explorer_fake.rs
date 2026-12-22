//! `SWEEPLOOM_SHOTS_FAKE=explorer`: a made-up saved scan of a drive for the Explorer shots.
//!
//! The same tree on every run: a user folder with two projects (build output, dependencies),
//! package and AI model caches, Downloads, and a few folders the walk could not read.

use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, InventoryReport, PathCategory, classify_path_component};

const MB: u64 = 1 << 20;
const GB: u64 = 1 << 30;

fn dir(path: &Path, bytes: u64, children: Vec<DirectoryNode>) -> DirectoryNode {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    DirectoryNode {
        path: path.to_path_buf(),
        logical_bytes: bytes,
        allocated_bytes: Some(bytes),
        files: (bytes / (2 * MB)).max(1),
        directories: children.len() as u64,
        newest_mtime: None,
        newest_source_mtime: None,
        newest_generated_mtime: None,
        category: classify_path_component(name),
        children,
        is_file: false,
        incomplete: false,
    }
}

fn file(path: &Path, bytes: u64) -> DirectoryNode {
    let mut node = dir(path, bytes, Vec::new());
    node.is_file = true;
    node.files = 1;
    node.category = PathCategory::Unknown;
    node
}

fn project(path: &Path, source: u64, target: u64, modules: u64) -> DirectoryNode {
    let kids = vec![
        dir(&path.join("target"), target, Vec::new()),
        dir(&path.join("node_modules"), modules, Vec::new()),
        dir(&path.join("src"), source, Vec::new()),
    ];
    dir(path, source + target + modules, kids)
}

/// The drive root the fake scan is of.
pub(super) fn root() -> PathBuf {
    PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" })
}

/// The user's home folder in the fake scan.
pub(super) fn home() -> PathBuf {
    root().join("Users").join("me")
}

/// The scan report, and the projects and `.git` folders it names.
pub(super) fn report() -> InventoryReport {
    let (root, home) = (root(), home());
    let github = home.join("Documents").join("GitHub");
    let (a, b) = (github.join("alpha"), github.join("beta"));
    let local = home.join("AppData").join("Local");
    let docs = dir(
        &home.join("Documents"),
        14 * GB,
        vec![dir(
            &github,
            13 * GB,
            vec![
                project(&a, 80 * MB, 9 * GB, 2 * GB),
                project(&b, 40 * MB, 1 * GB, GB / 2),
            ],
        )],
    );
    let app_data = dir(
        &home.join("AppData"),
        21 * GB,
        vec![dir(
            &local,
            21 * GB,
            vec![
                dir(&local.join("npm-cache"), 3 * GB, Vec::new()),
                dir(&local.join("Temp"), 4 * GB, Vec::new()),
                dir(&local.join("Programs"), 14 * GB, Vec::new()),
            ],
        )],
    );
    let cache = dir(
        &home.join(".cache"),
        18 * GB,
        vec![dir(
            &home.join(".cache").join("huggingface"),
            18 * GB,
            Vec::new(),
        )],
    );
    let lm = dir(
        &home.join(".lmstudio"),
        32 * GB,
        vec![dir(
            &home.join(".lmstudio").join("models"),
            32 * GB,
            Vec::new(),
        )],
    );
    let downloads = dir(
        &home.join("Downloads"),
        7 * GB,
        vec![
            file(&home.join("Downloads").join("installer.zip"), 4 * GB),
            file(&home.join("Downloads").join("backup.zip"), 3 * GB),
        ],
    );
    let me = dir(&home, 92 * GB, vec![docs, app_data, cache, lm, downloads]);
    let users = dir(&root.join("Users"), 92 * GB, vec![me]);
    let tree = dir(
        &root,
        150 * GB,
        vec![
            users,
            dir(&root.join("Windows"), 26 * GB, Vec::new()),
            dir(&root.join("Program Files"), 32 * GB, Vec::new()),
        ],
    );
    InventoryReport {
        root,
        tree,
        projects: vec![a.clone(), b],
        project_bytes: Vec::new(),
        project_disk_bytes: Vec::new(),
        entries: 4_874_256,
        errors: 3,
        capped: false,
        project_facts: Vec::new(),
        projects_truncated: false,
        walked: Vec::new(),
        git_roots: vec![a],
        unread: vec![
            PathBuf::from(if cfg!(windows) {
                "C:\\System Volume Information"
            } else {
                "/private/var/db"
            }),
            home.parent()
                .map_or_else(PathBuf::new, |users| users.join("Other")),
            PathBuf::from(if cfg!(windows) {
                "C:\\Windows\\CSC"
            } else {
                "/private/var/root"
            }),
        ],
    }
}
