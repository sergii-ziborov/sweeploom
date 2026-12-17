//! Reading identity from a synthetic `.git` (loose objects written by hand, no git binary).

use std::path::Path;

use crate::{Identity, read_identity};

/// zlib with one stored (uncompressed) deflate block.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let len = u16::try_from(data.len()).expect("small object");
    let mut out = vec![0x78, 0x01, 0x01];
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(data);
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

fn id(n: u32) -> String {
    format!("{n:040x}")
}

fn write_commit(git: &Path, n: u32, parent: Option<u32>) {
    let mut body = format!("tree {}\n", id(999));
    if let Some(p) = parent {
        body.push_str(&format!("parent {}\n", id(p)));
    }
    let t = 1_700_000_000 + u64::from(n) * 60;
    body.push_str(&format!(
        "author A <a@x> {t} +0000\ncommitter A <a@x> {t} +0000\n\nc{n}\n"
    ));
    let mut raw = format!("commit {}\0", body.len()).into_bytes();
    raw.extend_from_slice(body.as_bytes());
    let hex = id(n);
    let dir = git.join("objects").join(&hex[..2]);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(&hex[2..]), zlib_stored(&raw)).unwrap();
}

/// A repository at `root` with `config` and a first-parent chain of `commits` commits.
fn repo(root: &Path, config: &str, commits: u32) {
    let git = root.join(".git");
    std::fs::create_dir_all(git.join("objects")).unwrap();
    std::fs::create_dir_all(git.join("refs").join("heads")).unwrap();
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(git.join("config"), config).unwrap();
    for n in 1..=commits {
        write_commit(&git, n, (n > 1).then(|| n - 1));
    }
    if commits > 0 {
        std::fs::write(git.join("refs/heads/main"), format!("{}\n", id(commits))).unwrap();
    }
}

const BARE_CONFIG: &str = "[core]\n\trepositoryformatversion = 0\n";

#[test]
fn a_folder_without_git_has_no_identity() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_identity(dir.path()), Identity::default());
}

#[test]
fn the_remote_is_read_and_credentials_are_never_kept() {
    let dir = tempfile::tempdir().unwrap();
    let config = "[core]\n\tbare = false\n[http]\n\textraHeader = Authorization: Bearer SECRET\n\
        [remote \"origin\"]\n\turl = https://bot:SECRET@Host.example/Team/App.git\n";
    repo(dir.path(), config, 2);
    let identity = read_identity(dir.path());
    assert!(identity.git);
    assert_eq!(identity.remote.as_deref(), Some("host.example/team/app"));
    assert_eq!(
        identity.root_commit, None,
        "not read when there is a remote"
    );
    assert!(!format!("{identity:?}").contains("SECRET"));
}

#[test]
fn without_a_remote_the_first_parent_root_commit_is_read() {
    let dir = tempfile::tempdir().unwrap();
    repo(dir.path(), BARE_CONFIG, 3);
    let identity = read_identity(dir.path());
    assert_eq!(identity.remote, None);
    assert_eq!(identity.root_commit, Some(id(1)));
    let path_remote = format!("{BARE_CONFIG}[remote \"origin\"]\n\turl = ../other\n");
    let dir = tempfile::tempdir().unwrap();
    repo(dir.path(), &path_remote, 2);
    let identity = read_identity(dir.path());
    assert_eq!((identity.remote, identity.root_commit), (None, Some(id(1))));
}

#[test]
fn shallow_clones_and_unborn_heads_have_no_root_commit() {
    let dir = tempfile::tempdir().unwrap();
    repo(dir.path(), BARE_CONFIG, 2);
    std::fs::write(dir.path().join(".git/shallow"), format!("{}\n", id(1))).unwrap();
    let identity = read_identity(dir.path());
    assert!(identity.shallow);
    assert_eq!(identity.root_commit, None);
    let dir = tempfile::tempdir().unwrap();
    repo(dir.path(), BARE_CONFIG, 0);
    let identity = read_identity(dir.path());
    assert!(identity.git);
    assert_eq!(identity.root_commit, None);
}

#[test]
fn a_worktree_whose_main_repo_is_gone_is_git_without_identity() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir
        .path()
        .join("absent-drive")
        .join(".git")
        .join("worktrees")
        .join("wt");
    std::fs::write(
        dir.path().join(".git"),
        format!("gitdir: {}\n", gone.display()),
    )
    .unwrap();
    let identity = read_identity(dir.path());
    assert!(identity.git);
    assert_eq!((identity.remote, identity.root_commit), (None, None));
}
