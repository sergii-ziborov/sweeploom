//! Remote normalization, config parsing, fingerprints.

use std::path::PathBuf;

use crate::{
    Kind, LockRef, Member, choose_remote, fnv64, lock_sig, manifest_fp, normalize_remote,
    remote_urls,
};

#[test]
fn remote_normalization_table() {
    let rows = [
        (
            "https://github.com/Owner/Repo.git",
            Some("github.com/owner/repo"),
        ),
        (
            "git@github.com:owner/repo.git",
            Some("github.com/owner/repo"),
        ),
        (
            "ssh://git@GitHub.com:22/owner/repo",
            Some("github.com/owner/repo"),
        ),
        ("git+ssh://git@host/o/r/", Some("host/o/r")),
        ("git://host/o/r.git", Some("host/o/r")),
        ("http://host:8080/group/sub/r", Some("host/group/sub/r")),
        ("  https://host/o/r.git  ", Some("host/o/r")),
        ("https://host/o/r?ref=x#frag", Some("host/o/r")),
        ("../sibling", None),
        ("./here", None),
        ("/srv/git/r.git", None),
        ("~/repos/r", None),
        ("C:/repos/r.git", None),
        (r"C:\repos\r.git", None),
        (r"\\server\share\r.git", None),
        ("file:///srv/r.git", None),
        ("FILE://srv/r.git", None),
        ("repo-without-host", None),
        ("", None),
        ("https://host", None),
    ];
    for (url, want) in rows {
        assert_eq!(normalize_remote(url).as_deref(), want, "{url}");
    }
}

#[test]
fn tokens_and_user_names_are_stripped() {
    let rows = [
        "https://user:ghp_SECRET123@github.com/o/r.git",
        "https://ghp_SECRET123@github.com/o/r",
        "https://x-access-token:SECRET/with/slash@github.com/o/r",
        "https://oauth2:p@ss@github.com/o/r.git",
        "ssh://user:SECRET@github.com:2222/o/r",
        "user@github.com:o/r.git",
        "https://github.com/o/r.git?private_token=SECRET",
    ];
    for url in rows {
        let got = normalize_remote(url).unwrap();
        assert_eq!(got, "github.com/o/r", "{url}");
        for secret in ["secret", "ghp", "user", "oauth2", "token", "ss@"] {
            assert!(!got.contains(secret), "{url} -> {got}");
        }
    }
}

#[test]
fn only_remote_urls_are_read_from_a_config() {
    let config = r#"
[core]
    repositoryformatversion = 0
    url = https://not-a-remote/x
[http "https://h/"]
    extraHeader = Authorization: Bearer SECRET
[credential]
    helper = store
[url "https://mirror/"]
    insteadOf = https://h/
[remote "upstream"]
    url = https://h/up/r.git
    fetch = +refs/heads/*:refs/remotes/upstream/*
[remote "origin"]
    pushurl = https://push/o/r
    url = "git@h:o/r.git"
[remote.legacy]
    url = https://h/legacy/r
[branch "main"]
    remote = origin
"#;
    let urls = remote_urls(config);
    let names: Vec<&str> = urls.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["upstream", "origin", "legacy"]);
    assert!(
        urls.iter()
            .all(|(_, u)| !u.contains("SECRET") && !u.contains("not-a-remote"))
    );
    assert_eq!(
        choose_remote(&urls).as_deref(),
        Some("h/o/r"),
        "origin wins"
    );
    assert_eq!(
        choose_remote(&urls[..1]).as_deref(),
        Some("h/up/r"),
        "else the first"
    );
    let path_origin = vec![
        ("origin".to_owned(), "../local".to_owned()),
        ("b".to_owned(), "C:/repos/r.git".to_owned()),
    ];
    assert_eq!(
        choose_remote(&path_origin),
        None,
        "path remotes are no remote"
    );
}

#[test]
fn fnv_matches_the_reference_vector() {
    // FNV-1a 64 of "a" followed by our 0x1f separator, computed by hand from the spec.
    let mut want: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in [b'a', 0x1f] {
        want ^= u64::from(byte);
        want = want.wrapping_mul(0x0100_0000_01b3);
    }
    assert_eq!(fnv64([b"a".as_slice()]), want);
    assert_ne!(
        fnv64([b"ab".as_slice()]),
        fnv64([b"a".as_slice(), b"b".as_slice()])
    );
}

#[test]
fn fingerprints_ignore_order_and_lock_contents() {
    let member = |rel: &str| Member {
        rel: PathBuf::from(rel),
        kinds: vec![Kind::Npm],
    };
    let lock = |rel: &str, size| LockRef {
        rel: PathBuf::from(rel),
        size,
        mtime: 1,
    };
    let a = manifest_fp(
        "App",
        &[Kind::Npm],
        &[member("x"), member("y")],
        &[lock("y/l", 1)],
    );
    let b = manifest_fp(
        "app",
        &[Kind::Npm],
        &[member("y"), member("x")],
        &[lock("y/l", 9)],
    );
    assert_eq!(a, b);
    assert_ne!(
        a,
        manifest_fp("app", &[Kind::Npm], &[member("x")], &[lock("y/l", 1)])
    );
    assert_ne!(lock_sig(&[lock("l", 1)]), lock_sig(&[lock("l", 2)]));
    assert_eq!(
        lock_sig(&[lock("a", 1), lock("b", 1)]),
        lock_sig(&[lock("b", 1), lock("a", 1)])
    );
}
