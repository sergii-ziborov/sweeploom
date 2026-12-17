//! yarn.lock, classic (v1) and Berry (v2+). Both are read line by line: an
//! entry is a header at column 0 and `version` / `resolved` / `resolution`
//! fields at an indent of two.
//!
//! Classic names the tarball URL of every package, so only entries on
//! registry.yarnpkg.com or registry.npmjs.org are sent. Berry names no registry
//! for the default one, but records `__archiveUrl` for a package that comes
//! from another, so those and aliases are not sent. A private default registry
//! set in `.yarnrc.yml` cannot be seen from the lockfile.

use crate::model::{Package, push};

use super::other::host_of;

const PUBLIC_HOSTS: [&str; 2] = ["registry.yarnpkg.com", "registry.npmjs.org"];
const FILE: &str = "yarn.lock";

#[derive(Default)]
struct Entry {
    header: String,
    version: String,
    resolved: String,
    resolution: String,
}

pub(super) fn collect(text: &str, out: &mut Vec<Package>, notes: &mut Vec<String>) -> bool {
    let berry = text.lines().any(|line| line.trim_end() == "__metadata:");
    let entries = entries(text);
    if entries.is_empty() && !berry && !text.contains("yarn lockfile v1") {
        return false;
    }
    let mut skipped = 0;
    for entry in &entries {
        if semver::Version::parse(&entry.version).is_err() {
            continue;
        }
        let found = if berry {
            berry_entry(entry)
        } else {
            classic_entry(entry)
        };
        match found {
            Found::Name(name) => push(out, &name, &entry.version, "npm", FILE),
            Found::Private => skipped += 1,
            Found::Local => {}
        }
    }
    if skipped > 0 {
        notes.push(format!(
            "{FILE} entries from another registry, or aliased, were not sent: {skipped}."
        ));
    }
    true
}

enum Found {
    /// A public registry package with this name.
    Name(String),
    /// Possibly a private package: its name stays here.
    Private,
    /// Not a registry package at all (workspace, patch, link, git, file).
    Local,
}

fn classic_entry(entry: &Entry) -> Found {
    let spec = entry.header.split(',').next().unwrap_or_default();
    let Some((name, _)) = spec.trim().trim_matches('"').rsplit_once('@') else {
        return Found::Local;
    };
    if name.is_empty() || name.chars().skip(1).any(|ch| ch == '@') {
        return Found::Private;
    }
    let public = entry.resolved.starts_with("https://")
        && host_of(&entry.resolved).is_some_and(|host| PUBLIC_HOSTS.contains(&host.as_str()));
    if public {
        Found::Name(name.to_owned())
    } else {
        Found::Private
    }
}

fn berry_entry(entry: &Entry) -> Found {
    let resolution = entry.resolution.as_str();
    let Some(at) = resolution.get(1..).and_then(|rest| rest.find('@')) else {
        return Found::Local;
    };
    let (name, rest) = resolution.split_at(at + 1);
    let Some(rest) = rest.strip_prefix("@npm:") else {
        return Found::Local;
    };
    let (version, parameters) = rest.split_once("::").unwrap_or((rest, ""));
    if version != entry.version {
        return Found::Private;
    }
    let archive = parameters
        .split('&')
        .find_map(|part| part.strip_prefix("__archiveUrl="));
    if archive.is_some_and(|url| !archive_is_public(url)) {
        return Found::Private;
    }
    Found::Name(name.to_owned())
}

/// A percent-encoded `__archiveUrl` on a public registry.
fn archive_is_public(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    PUBLIC_HOSTS
        .iter()
        .any(|host| url.starts_with(&format!("https%3a%2f%2f{host}%2f")))
}

fn entries(text: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            open = line.ends_with(':') && !line.starts_with("__metadata");
            if open {
                all.push(Entry {
                    header: line.trim_end_matches(':').to_owned(),
                    ..Entry::default()
                });
            }
            continue;
        }
        let Some(field) = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' '))
        else {
            continue;
        };
        let (Some(entry), Some((key, value))) = (
            all.last_mut().filter(|_| open),
            field.split_once([' ', ':']),
        ) else {
            continue;
        };
        let value = value
            .trim_start_matches(':')
            .trim()
            .trim_matches('"')
            .to_owned();
        match key {
            "version" => entry.version = value,
            "resolved" => entry.resolved = value,
            "resolution" => entry.resolution = value,
            _ => {}
        }
    }
    all
}
