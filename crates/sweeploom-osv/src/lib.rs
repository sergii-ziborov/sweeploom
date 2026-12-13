//! Known vulnerabilities for packages this machine can name.
//!
//! Queries go to `api.osv.dev` through `curl`. Each query is a package name,
//! an ecosystem, and a version. Paths, Mac applications, and Homebrew formulae
//! are not an OSV ecosystem and are not sent.

use std::path::Path;

mod apk;
mod ask;
mod collect;
mod dpkg;
mod http;
mod lang_parse;
mod langs;
mod model;
mod project;
mod query;
mod release;
mod rpm;

pub use model::{Hit, Package, Report};

/// Read local package databases and ask OSV which exact versions have advisories.
///
/// An empty `hits` list means OSV reported none for the packages that were sent.
/// A transport failure is an error, not a clean result.
pub fn check(home: &Path) -> Result<Report, String> {
    let (packages, notes) = collect::local(home);
    check_packages(packages, notes)
}

/// Scan resolved package versions in the selected project. Only package
/// identities and versions are sent to OSV; the project's path stays local.
pub fn check_project(root: &Path) -> Result<Report, String> {
    let (packages, notes) = project::collect(root)?;
    check_packages(packages, notes)
}

fn check_packages(packages: Vec<Package>, mut notes: Vec<String>) -> Result<Report, String> {
    let packages = collect::limit(packages, &mut notes);
    if packages.is_empty() {
        notes.push("No supported package versions were available to check.".to_owned());
        return Ok(Report {
            checked: 0,
            hits: Vec::new(),
            notes,
        });
    }
    let (mut hits, warnings) = ask::resolve(&packages)?;
    notes.extend(warnings);
    hits.sort_by(|left, right| {
        (&left.ecosystem, &left.package, &left.version, &left.id).cmp(&(
            &right.ecosystem,
            &right.package,
            &right.version,
            &right.id,
        ))
    });
    Ok(Report {
        checked: packages.len(),
        hits,
        notes,
    })
}
