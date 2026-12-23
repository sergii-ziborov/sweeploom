//! Cached project checks and conversion of query results into local reports.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::advisory::Kind;
use crate::cache::OsvCache;
use crate::model::{Hit, Package, PkgKey, Report};
use crate::project::ProjectOptions;
use crate::project_many::{self, Many};
use crate::scale::{self, Budget, QueryOutcome};

/// Check each project with the shared cache. Only package identities enter the
/// cache and network requests; folder usage is attached after the query.
pub fn check_projects_cached(roots: &[PathBuf], cache: &mut OsvCache) -> Result<Report, String> {
    let many = project_many::collect(roots, &ProjectOptions::default())?;
    let keys: Vec<PkgKey> = many.packages.iter().map(PkgKey::from).collect();
    let mut outcome = scale::query(&keys, cache, &Budget::default(), &AtomicBool::new(false));
    Ok(report_from_outcome(many, &mut outcome))
}

fn report_from_outcome(many: Many, outcome: &mut QueryOutcome) -> Report {
    let mut notes = many.notes;
    notes.append(&mut outcome.notes);
    let unchecked = outcome.unchecked.len();
    let mut hits = Vec::new();
    for (package, used_in) in many.packages.iter().zip(many.used_in) {
        let key = PkgKey::from(package);
        let Some(ids) = outcome.by_key.get(&key) else {
            continue;
        };
        for id in ids {
            hits.push(hit(package, used_in.clone(), id, outcome));
        }
    }
    if hits.iter().any(|hit| !hit.detailed) {
        notes.push(
            "Some advisory details are unavailable; ids and package matches are still shown."
                .to_owned(),
        );
    }
    hits.sort_by(|a, b| {
        (&a.ecosystem, &a.package, &a.version, &a.id).cmp(&(
            &b.ecosystem,
            &b.package,
            &b.version,
            &b.id,
        ))
    });
    Report {
        checked: many.packages.len().saturating_sub(unchecked),
        packages: many.packages,
        hits,
        notes,
        partial: many.cut || outcome.partial,
    }
}

fn hit(package: &Package, used_in: Vec<PathBuf>, id: &str, outcome: &QueryOutcome) -> Hit {
    let detail = outcome.advisories.get(id);
    Hit {
        package: package.name.clone(),
        version: package.version.clone(),
        ecosystem: package.ecosystem.clone(),
        source: package.source.clone(),
        id: id.to_owned(),
        summary: detail.map(|item| item.summary.clone()).unwrap_or_default(),
        description: detail
            .map(|item| item.description.clone())
            .unwrap_or_default(),
        references: detail
            .map(|item| item.references.clone())
            .unwrap_or_default(),
        severity: detail.map(|item| item.severity.clone()).unwrap_or_default(),
        cvss: detail.and_then(|item| item.cvss.clone()),
        aliases: detail.map(|item| item.aliases.clone()).unwrap_or_default(),
        published: detail
            .map(|item| item.published.clone())
            .unwrap_or_default(),
        modified: detail.map(|item| item.modified.clone()).unwrap_or_default(),
        kind: detail.map_or(Kind::Vulnerability, |item| item.kind),
        fixed: detail.map_or_else(Vec::new, |item| {
            item.fixed_in(&package.ecosystem, &package.name, &package.version)
        }),
        detailed: detail.is_some(),
        used_in,
    }
}

#[cfg(test)]
#[path = "cached_tests.rs"]
mod tests;
