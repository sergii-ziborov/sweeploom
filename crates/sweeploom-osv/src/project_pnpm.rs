//! pnpm-lock.yaml, read line by line with no YAML parser.
//!
//! Only the `packages:` section is used. Each entry there is a key at an indent
//! of two and a one-line `resolution: {...}` at an indent of four. Three
//! generations of keys exist: `/name/1.2.3_peers` (lockfileVersion 5),
//! `/name@1.2.3(peers)` (6 to 8) and `name@1.2.3(peers)` (9). Before 9 a key
//! without a leading slash names a registry host, and in every version a
//! `tarball`, git, or directory resolution is a package from somewhere other
//! than the default registry; none of those are sent.

use crate::model::{Package, push};

use super::other::host_of;

const FILE: &str = "pnpm-lock.yaml";
const PUBLIC_HOSTS: [&str; 2] = ["registry.npmjs.org", "registry.yarnpkg.com"];
/// Resolution keys that mean the package is not a plain registry tarball.
const NOT_REGISTRY: [&str; 5] = ["directory", "repo", "commit", "type", "path"];

pub(super) fn collect(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let Some(major) = lockfile_major(text) else {
        return false;
    };
    let mut skipped = 0;
    let mut in_packages = false;
    let mut entry: Option<(String, String)> = None;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim_start().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            emit(entry.take(), major, out, &mut skipped);
            in_packages = line == "packages:";
        } else if !in_packages {
            continue;
        } else if let Some(field) = line
            .strip_prefix("    ")
            .filter(|rest| !rest.starts_with(' '))
        {
            if let (Some(entry), Some(value)) = (entry.as_mut(), field.strip_prefix("resolution:"))
            {
                entry.1 = value.trim().to_owned();
            }
        } else if let Some(key) = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' '))
        {
            emit(entry.take(), major, out, &mut skipped);
            if let Some(key) = key.strip_suffix(':') {
                entry = Some((key.to_owned(), String::new()));
            }
        }
    }
    emit(entry.take(), major, out, &mut skipped);
    if skipped > 0 {
        notes.push(format!(
            "{FILE} entries from another registry, a git repository, or a folder were not sent: {skipped}."
        ));
    }
    true
}

fn lockfile_major(text: &str) -> Option<u32> {
    let value = text
        .lines()
        .find_map(|line| line.strip_prefix("lockfileVersion:"))?;
    let digits: String = value
        .trim()
        .trim_matches(['\'', '"'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn emit(entry: Option<(String, String)>, major: u32, out: &mut Vec<Package>, skipped: &mut usize) {
    let Some((key, resolution)) = entry else {
        return;
    };
    let key = key.trim().trim_matches(['\'', '"']);
    if major < 9 && !key.starts_with('/') {
        *skipped += 1;
        return;
    }
    let Some((name, version)) = split_key(key.trim_start_matches('/'), major) else {
        return;
    };
    if semver::Version::parse(version).is_err() {
        return;
    }
    if registry_resolution(&resolution) {
        push(out, name, version, "npm", FILE);
    } else {
        *skipped += 1;
    }
}

/// `(name, version)` of a key with its leading slash removed.
fn split_key(key: &str, major: u32) -> Option<(&str, &str)> {
    let (name, version) = if major < 6 {
        let (name, version) = key.rsplit_once('/')?;
        (name, version.split('_').next()?)
    } else {
        let key = key.split('(').next()?;
        let at = key.get(1..)?.rfind('@')? + 1;
        (&key[..at], &key[at + 1..])
    };
    (!name.is_empty() && !version.is_empty()).then_some((name, version))
}

/// A `{integrity: ..., tarball: ...}` resolution of a package from a public
/// registry: it has an integrity hash, names no git or folder source, and a
/// tarball URL, when there is one, is on a public host.
fn registry_resolution(resolution: &str) -> bool {
    let inner = resolution
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}');
    let (mut integrity, mut tarball_ok) = (false, true);
    for pair in inner.split(", ") {
        let Some((key, value)) = pair.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim().trim_matches(['\'', '"']), value.trim());
        if NOT_REGISTRY.contains(&key) {
            return false;
        }
        match key {
            "integrity" => integrity = !value.is_empty(),
            "tarball" => {
                tarball_ok = value.starts_with("https://")
                    && host_of(value).is_some_and(|host| PUBLIC_HOSTS.contains(&host.as_str()));
            }
            _ => {}
        }
    }
    integrity && tarball_ok
}
