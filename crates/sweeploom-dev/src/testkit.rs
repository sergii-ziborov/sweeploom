//! Test support: throwaway Git repositories in the temp folder. Never used at runtime.
//!
//! Everything lives under the OS temp directory in a uniquely named folder, so
//! no helper here can reach a real project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use sweeploom_core::{NetworkSnapshot, ProcessKey, ProcessSafetyClass, ProcessSnapshot};

/// A new empty folder under the temp directory.
#[must_use]
pub fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let root =
        std::env::temp_dir().join(format!("sweeploom-{name}-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp dir");
    root
}

/// Run `git -C root args` and require success.
pub fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("git must be installed to run this test");
    assert!(status.success(), "git {args:?} failed");
}

/// A Cargo project in its own Git repository with one commit and then one
/// uncommitted edit, so the worktree is dirty. `target/` is git-ignored and
/// holds a file written two days ago.
#[must_use]
pub fn dirty_cargo_repo(name: &str) -> PathBuf {
    let root = temp_dir(name);
    fs::create_dir_all(root.join("src")).expect("src");
    fs::create_dir_all(root.join("target").join("debug").join("deps")).expect("target");
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").expect("manifest");
    fs::write(root.join("src").join("lib.rs"), "pub fn one() {}\n").expect("lib");
    fs::write(root.join(".gitignore"), "target/\n").expect("ignore");
    fs::write(
        root.join("target")
            .join("debug")
            .join("deps")
            .join("a.rlib"),
        vec![0_u8; 4096],
    )
    .expect("artifact");
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.email", "test@sweeploom.local"]);
    git(&root, &["config", "user.name", "SweepLoom Test"]);
    git(&root, &["config", "commit.gpgsign", "false"]);
    // weavatrix-git compares bytes; a CRLF checkout would look like an edit.
    git(&root, &["config", "core.autocrlf", "false"]);
    git(&root, &["add", "Cargo.toml", "src", ".gitignore"]);
    git(&root, &["commit", "-q", "-m", "init"]);
    fs::write(
        root.join("src").join("lib.rs"),
        "pub fn one() { /* wip */ }\n",
    )
    .expect("edit");
    age_tree(&root.join("target"), Duration::from_secs(2 * 86_400));
    root
}

/// Set the modification time of `root` and everything under it to `age` ago.
pub fn age_tree(root: &Path, age: Duration) {
    let stamp = SystemTime::now() - age;
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            stack.extend(
                fs::read_dir(&path)
                    .expect("read dir")
                    .flatten()
                    .map(|e| e.path()),
            );
        }
        open_for_times(&path)
            .set_times(fs::FileTimes::new().set_modified(stamp))
            .expect("set mtime");
    }
}

/// Windows only opens directories with `FILE_FLAG_BACKUP_SEMANTICS` and write access.
fn open_for_times(path: &Path) -> fs::File {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000)
            .open(path)
    };
    #[cfg(not(windows))]
    let file = fs::File::open(path);
    file.expect("open for times")
}

/// A live process whose working directory is `cwd`.
#[must_use]
pub fn process(name: &str, cwd: &Path) -> ProcessSnapshot {
    ProcessSnapshot {
        key: ProcessKey::new(4242, None),
        pid: 4242,
        parent: None,
        name: name.into(),
        exe: None,
        cwd: Some(cwd.to_path_buf()),
        command: Vec::new(),
        started_at: None,
        runtime: Duration::ZERO,
        rss_bytes: 1,
        virtual_bytes: 1,
        cpu_percent: 0.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: 0,
        disk_write_delta: 0,
        network: NetworkSnapshot::default(),
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::Unknown,
    }
}
