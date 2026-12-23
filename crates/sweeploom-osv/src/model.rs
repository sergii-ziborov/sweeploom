//! A package SweepLoom can name, and an OSV advisory for one of its versions.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::advisory::Kind;

/// One installed package whose ecosystem OSV understands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Package name as that ecosystem spells it.
    pub name: String,
    /// Installed version. Never a path.
    pub version: String,
    /// OSV ecosystem, for example `PyPI` or `Ubuntu:24.04:LTS`.
    pub ecosystem: String,
    /// Where the name was read: `dpkg`, `apk`, `rpm`, `pip`, `npm`, `cargo`, `gem`, `composer`.
    pub source: String,
}

/// One advisory OSV returned for an installed version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    /// Package name.
    pub package: String,
    /// Installed version that OSV matched.
    pub version: String,
    /// OSV ecosystem sent with the query.
    pub ecosystem: String,
    /// Local source, such as `pip` or `dpkg`.
    pub source: String,
    /// OSV id, such as `GHSA-...` or `UBUNTU-CVE-...`.
    pub id: String,
    /// Short summary. Empty when the advisory body was not fetched.
    pub summary: String,
    /// Full bounded plain-text description. Empty when unavailable.
    pub description: String,
    /// Validated HTTP(S) references from OSV.
    pub references: Vec<String>,
    /// `LOW`, `MEDIUM`, `HIGH` or `CRITICAL`, from the database or the CVSS
    /// vector. Empty when OSV gives neither.
    pub severity: String,
    /// CVSS vector, when OSV gives one.
    pub cvss: Option<String>,
    /// Other ids for the same issue, such as the CVE.
    pub aliases: Vec<String>,
    /// When the advisory was published (RFC 3339). Empty when unknown.
    pub published: String,
    /// When the advisory last changed (RFC 3339). Empty when unknown.
    pub modified: String,
    /// A vulnerability, or an informational "unmaintained" notice.
    pub kind: Kind,
    /// Fixed releases for this package in the advisory's OSV ranges.
    pub fixed: Vec<String>,
    /// Whether the advisory record was retrieved.
    pub detailed: bool,
    /// Project folders whose lockfiles name this exact version. Local only and
    /// never sent to OSV. Empty for installed-package checks.
    pub used_in: Vec<PathBuf>,
}

/// Result of one check. `hits` is empty when OSV reports no advisory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Every distinct local package selected for this check, including versions
    /// for which OSV returned no advisory. No local paths are included.
    pub packages: Vec<Package>,
    /// Packages whose name and version were sent.
    pub checked: usize,
    /// Advisories for those exact versions.
    pub hits: Vec<Hit>,
    /// What was sent, what was skipped, and any cap.
    pub notes: Vec<String>,
    /// True when some packages were not checked: a request to OSV failed or a
    /// package cap was reached. `notes` say which.
    pub partial: bool,
}

/// The identity OSV is asked about: ecosystem, name and exact version. Never a path.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PkgKey {
    /// OSV ecosystem, for example `crates.io` or `npm`.
    pub ecosystem: String,
    /// Package name as that ecosystem spells it.
    pub name: String,
    /// Exact version.
    pub version: String,
}

impl PkgKey {
    /// A key, or `None` when the name or version could not be a package
    /// (empty, a path, a dev version).
    #[must_use]
    pub fn new(ecosystem: &str, name: &str, version: &str) -> Option<Self> {
        let (name, version) = (name.trim(), version.trim());
        (name_ok(name) && version_ok(version) && !ecosystem.is_empty()).then(|| Self {
            ecosystem: ecosystem.to_owned(),
            name: name.to_owned(),
            version: version.to_owned(),
        })
    }
}

impl From<&Package> for PkgKey {
    fn from(pkg: &Package) -> Self {
        Self {
            ecosystem: pkg.ecosystem.clone(),
            name: pkg.name.clone(),
            version: pkg.version.clone(),
        }
    }
}

pub(crate) fn push(
    out: &mut Vec<Package>,
    name: &str,
    version: &str,
    ecosystem: &str,
    source: &str,
) {
    let name = name.trim();
    let version = version.trim();
    if !name_ok(name) || !version_ok(version) || ecosystem.is_empty() {
        return;
    }
    out.push(Package {
        name: name.to_owned(),
        version: version.to_owned(),
        ecosystem: ecosystem.to_owned(),
        source: source.to_owned(),
    });
}

pub(crate) fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.chars().any(char::is_control)
        && !name.starts_with('.')
}

pub(crate) fn version_ok(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 80
        && !version.contains([' ', '/', '\\'])
        && !version.starts_with("dev-")
}

/// OSV ids are placed in a URL path, so only a short safe token is fetched.
pub(crate) fn id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && id.len() <= 80
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':'))
}

#[cfg(test)]
mod tests {
    use super::{id_ok, push, version_ok};

    #[test]
    fn paths_and_dev_versions_are_not_packages() {
        let mut out = Vec::new();
        push(&mut out, "requests", "../local", "PyPI", "pip");
        push(&mut out, "requests", "dev-main", "PyPI", "pip");
        push(&mut out, "vendor/pkg", "1.2.3", "Packagist", "composer");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "vendor/pkg");
        assert!(version_ok("3.0.13-0ubuntu3.1"));
        assert!(!version_ok("file:../local"));
    }

    #[test]
    fn advisory_ids_stay_url_safe() {
        assert!(id_ok("GHSA-462w-v97r-4m45"));
        assert!(id_ok("ALSA-2026:89757"));
        assert!(!id_ok("../etc/passwd"));
        assert!(!id_ok(""));
    }
}
