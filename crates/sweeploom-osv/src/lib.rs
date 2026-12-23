//! Known vulnerabilities for packages this machine can name.
//!
//! Queries go to `api.osv.dev` through `curl`. Each query is a package name,
//! an ecosystem, and a version. Paths, Mac applications, and Homebrew formulae
//! are not an OSV ecosystem and are not sent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

mod advisory;
mod apk;
mod ask;
mod cache;
mod cached;
mod collect;
mod cvss;
mod dpkg;
#[cfg(test)]
mod fake_osv;
mod fetch;
mod http;
mod hydrate;
mod lang_parse;
mod langs;
mod model;
mod project;
mod project_many;
mod query;
mod release;
mod rpm;
mod scale;
#[cfg(test)]
mod test_dirs;

pub use advisory::{Advisory, Kind};
pub use ask::Net as Transport;
pub use cache::{ADVISORY_TTL, KEY_TTL, OsvCache, now_secs};
pub use cached::check_projects_cached;
pub use cvss::{Severity, band, base_score};
pub use model::{Hit, Package, PkgKey, Report};
pub use project::{LOCKFILE_NAMES, ProjectOptions};
pub use scale::{Budget, QueryOutcome, query, query_with};

/// Read local package databases and ask OSV which exact versions have advisories.
///
/// An empty `hits` list means OSV reported none for the packages that were sent.
/// A transport failure is an error, not a clean result.
pub fn check(home: &Path) -> Result<Report, String> {
    let (packages, mut notes) = collect::local(home);
    let packages = collect::limit(packages, &mut notes);
    check_packages(packages, notes, &ask::Net::live())
}

/// Scan resolved package versions in the selected project. Only package
/// identities and versions are sent to OSV; the project's path stays local.
pub fn check_project(root: &Path) -> Result<Report, String> {
    check_projects(&[root.to_path_buf()])
}

/// Scan the lockfiles of each project folder and of its members, and ask OSV
/// once for every distinct package version. Each hit says which folders use it. A lockfile
/// that cannot be read, or a request to OSV that fails, is a note and a
/// `partial` report; only a check where every request failed is an error.
pub fn check_projects(roots: &[PathBuf]) -> Result<Report, String> {
    check_projects_with_options(roots, &ProjectOptions::default())
}

/// [`check_projects`] with options: whether go.sum is read, and which Go
/// module prefixes are private. Each project's members are read too, and a
/// lockfile in a member is named by its path below the project.
pub fn check_projects_with_options(
    roots: &[PathBuf],
    options: &ProjectOptions,
) -> Result<Report, String> {
    check_projects_net(roots, options, &ask::Net::live())
}

/// True when `root` holds a lockfile that [`check_project`] reads.
#[must_use]
pub fn has_lockfile(root: &Path) -> bool {
    project::has_lockfile(root)
}

#[cfg(test)]
fn check_projects_with(roots: &[PathBuf], net: &ask::Net) -> Result<Report, String> {
    check_projects_net(roots, &ProjectOptions::default(), net)
}

fn check_projects_net(
    roots: &[PathBuf],
    options: &ProjectOptions,
    net: &ask::Net,
) -> Result<Report, String> {
    let many = project_many::collect(roots, options)?;
    let usage: HashMap<(String, String, String), Vec<PathBuf>> = many
        .packages
        .iter()
        .zip(many.used_in)
        .map(|(pkg, used)| {
            (
                (pkg.ecosystem.clone(), pkg.name.clone(), pkg.version.clone()),
                used,
            )
        })
        .collect();
    let mut report = check_packages(many.packages, many.notes, net)?;
    for hit in &mut report.hits {
        let key = (
            hit.ecosystem.clone(),
            hit.package.clone(),
            hit.version.clone(),
        );
        hit.used_in = usage.get(&key).cloned().unwrap_or_default();
    }
    report.partial |= many.cut;
    Ok(report)
}

fn check_packages(
    packages: Vec<Package>,
    mut notes: Vec<String>,
    net: &ask::Net,
) -> Result<Report, String> {
    if packages.is_empty() {
        notes.push("No supported package versions were available to check.".to_owned());
        return Ok(Report {
            packages,
            checked: 0,
            hits: Vec::new(),
            notes,
            partial: false,
        });
    }
    let mut resolved = ask::resolve(&packages, net)?;
    notes.append(&mut resolved.notes);
    resolved.hits.sort_by(|left, right| {
        (&left.ecosystem, &left.package, &left.version, &left.id).cmp(&(
            &right.ecosystem,
            &right.package,
            &right.version,
            &right.id,
        ))
    });
    Ok(Report {
        checked: packages.len() - resolved.unchecked,
        packages,
        hits: resolved.hits,
        notes,
        partial: resolved.unchecked > 0,
    })
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
