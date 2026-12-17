//! Project identity: normalized git remote, root commit, manifest fingerprint.
//!
//! Identity is not a unique key: two clones of one remote are two projects. It is only used to
//! recognise a project after a move.

use serde::{Deserialize, Serialize};

use crate::kind::Kind;
use crate::model::{LockRef, Member};

/// What recognises a project after a move.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// The project root is a git repository root.
    #[serde(default)]
    pub git: bool,
    /// Normalized remote (`host/owner/repo`, lowercase, no scheme, userinfo, port or `.git`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// Hex id of the first-parent root commit. Only read when there is no remote, and `None`
    /// for shallow clones (their boundary moves on every fetch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_commit: Option<String>,
    /// The repository is a shallow clone.
    #[serde(default)]
    pub shallow: bool,
    /// Fingerprint of name, kinds and layout. Only ever suggests a re-link, never makes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_fp: Option<u64>,
}

impl Identity {
    /// A strong match: the same remote, or no remote on either side and the same root commit.
    /// A fork (another remote) never matches, even with the same root commit.
    #[must_use]
    pub fn strong_match(&self, other: &Self) -> bool {
        match (&self.remote, &other.remote) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.root_commit.is_some() && self.root_commit == other.root_commit,
            _ => false,
        }
    }

    /// The manifest fingerprints agree (a suggestion only).
    #[must_use]
    pub fn weak_match(&self, other: &Self) -> bool {
        self.manifest_fp.is_some() && self.manifest_fp == other.manifest_fp
    }
}

/// Normalize a git remote URL to `host/path`, or `None` for a local path remote.
///
/// The scheme, userinfo (user names and tokens), port, query, fragment and `.git` suffix are
/// dropped, so no credential is ever stored.
#[must_use]
pub fn normalize_remote(url: &str) -> Option<String> {
    let url = url.trim().split(['?', '#']).next()?.trim();
    if url.is_empty() || is_path_remote(url) {
        return None;
    }
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        let rest = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        (strip_port(authority), path)
    } else {
        let rest = url.rsplit_once('@').map_or(url, |(_, after)| after);
        let (host, path) = rest.split_once(':')?;
        if host.contains(['/', '\\']) {
            return None;
        }
        (host, path)
    };
    let host = host.trim().to_lowercase();
    let path = path.trim_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_end_matches('/');
    if host.is_empty() || path.is_empty() || host.contains([':', '@', ' ']) || path.contains('@') {
        return None;
    }
    Some(format!("{host}/{}", path.to_lowercase()))
}

fn strip_port(authority: &str) -> &str {
    match authority.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => authority,
    }
}

/// `../x`, `/srv/x.git`, `C:/repos/x.git`, `\\server\x`, `~/x`: no network identity.
fn is_path_remote(url: &str) -> bool {
    let bytes = url.as_bytes();
    url.starts_with(['/', '\\', '.', '~'])
        || (bytes.len() >= 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes.len() == 2 || matches!(bytes[2], b'/' | b'\\')))
}

/// The `url` of every `[remote "name"]` section of a git config text, in file order. Nothing
/// else in the config is read (no credentials, headers or other sections).
#[must_use]
pub fn remote_urls(config: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut remote: Option<String> = None;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            remote = remote_section(line);
            continue;
        }
        let Some(name) = &remote else { continue };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("url") {
            let value = value.trim().trim_matches('"').trim();
            if !value.is_empty() {
                out.push((name.clone(), value.to_owned()));
            }
        }
    }
    out
}

fn remote_section(header: &str) -> Option<String> {
    let inner = header.strip_prefix('[')?.split(']').next()?.trim();
    if let Some(rest) = inner.strip_prefix("remote") {
        let rest = rest.trim();
        if let Some(name) = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
            return Some(name.to_owned());
        }
    }
    let (section, name) = inner.split_once('.')?;
    section
        .eq_ignore_ascii_case("remote")
        .then(|| name.to_owned())
}

/// The normalized remote to use: `origin`, else the first remote that normalizes.
#[must_use]
pub fn choose_remote(urls: &[(String, String)]) -> Option<String> {
    urls.iter()
        .filter(|(name, _)| name == "origin")
        .chain(urls.iter())
        .find_map(|(_, url)| normalize_remote(url))
}

/// FNV-1a 64 over byte chunks (each chunk is followed by a separator byte).
#[must_use]
pub fn fnv64<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in chunks {
        for byte in chunk.iter().chain(std::iter::once(&0x1f)) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Fingerprint of a project's name, kinds, member layout and lockfile names. Stable across
/// edits to lockfile contents; equal for scaffolds, so it only ever suggests a re-link.
#[must_use]
pub fn manifest_fp(name: &str, kinds: &[Kind], members: &[Member], locks: &[LockRef]) -> u64 {
    let mut parts = vec![name.to_lowercase()];
    parts.extend(kinds.iter().map(|k| format!("{k:?}")));
    let mut layout: Vec<String> = members
        .iter()
        .map(|m| format!("m:{}", m.rel.to_string_lossy()))
        .chain(
            locks
                .iter()
                .map(|l| format!("l:{}", l.rel.to_string_lossy())),
        )
        .collect();
    layout.sort_unstable();
    parts.extend(layout);
    fnv64(parts.iter().map(String::as_bytes))
}

/// Signature of the lockfiles (relative path, size, mtime): changes when any lockfile changes.
#[must_use]
pub fn lock_sig(locks: &[LockRef]) -> u64 {
    let mut rows: Vec<String> = locks
        .iter()
        .map(|l| format!("{}|{}|{}", l.rel.to_string_lossy(), l.size, l.mtime))
        .collect();
    rows.sort_unstable();
    fnv64(rows.iter().map(String::as_bytes))
}
