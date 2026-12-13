//! Ask OSV about exact package versions, then attach summaries for the first ids.

use std::collections::{HashMap, HashSet};

use crate::http;
use crate::model::{Hit, Package, id_ok};
use crate::query::{self, Advisory, Slot};

const BATCH: usize = 100;
const PAGES: usize = 4;
const HYDRATE: usize = 40;
const MAX_HITS: usize = 400;
const QUERYBATCH: &str = "https://api.osv.dev/v1/querybatch";

pub(crate) fn resolve(packages: &[Package]) -> Result<(Vec<Hit>, Vec<String>), String> {
    let (ids_for, more_pages) = fetch_ids(packages)?;
    let details = hydrate(&ids_for);
    let total: usize = ids_for.iter().map(Vec::len).sum();
    let hits = hits(packages, &ids_for, &details);
    let mut notes = Vec::new();
    if total > MAX_HITS || more_pages {
        notes.push(
            "Some advisories were omitted because the OSV result limit was reached.".to_owned(),
        );
    }
    if hits.iter().any(|hit| !hit.detailed) {
        notes.push(
            "Some advisory details are unavailable. Open their OSV links for the full records."
                .to_owned(),
        );
    }
    Ok((hits, notes))
}

fn fetch_ids(packages: &[Package]) -> Result<(Vec<Vec<String>>, bool), String> {
    let mut found = vec![Vec::new(); packages.len()];
    let mut pending: Vec<(usize, Option<String>)> =
        (0..packages.len()).map(|index| (index, None)).collect();
    for _ in 0..PAGES {
        if pending.is_empty() {
            break;
        }
        pending = one_pass(packages, &pending, &mut found)?;
    }
    Ok((found, !pending.is_empty()))
}

fn one_pass(
    packages: &[Package],
    pending: &[(usize, Option<String>)],
    found: &mut [Vec<String>],
) -> Result<Vec<(usize, Option<String>)>, String> {
    let mut next = Vec::new();
    for chunk in pending.chunks(BATCH) {
        let queries: Vec<(&Package, Option<&str>)> = chunk
            .iter()
            .map(|(index, token)| (&packages[*index], token.as_deref()))
            .collect();
        let slots = query::parse_batch(&http::post_json(QUERYBATCH, &query::body(&queries))?)?;
        if slots.len() != chunk.len() {
            return Err("OSV returned a different number of results than queries".to_owned());
        }
        for (slot, (index, _)) in slots.into_iter().zip(chunk.iter()) {
            keep(&slot, &mut found[*index]);
            if let Some(token) = slot.next {
                next.push((*index, Some(token)));
            }
        }
    }
    Ok(next)
}

fn keep(slot: &Slot, into: &mut Vec<String>) {
    for id in &slot.ids {
        if id_ok(id) && !into.iter().any(|have| have == id) {
            into.push(id.clone());
        }
    }
}

fn hydrate(ids_for: &[Vec<String>]) -> HashMap<String, Advisory> {
    let mut seen = HashSet::new();
    let ids: Vec<_> = ids_for
        .iter()
        .flatten()
        .take(MAX_HITS)
        .filter(|id| seen.insert(id.as_str()))
        .take(HYDRATE)
        .collect();
    let mut details = HashMap::new();
    for group in ids.chunks(8) {
        std::thread::scope(|scope| {
            let requests: Vec<_> = group
                .iter()
                .map(|id| {
                    scope.spawn(move || {
                        let url = format!("https://api.osv.dev/v1/vulns/{id}");
                        let body = http::get(&url).ok()?;
                        Some(((*id).clone(), query::advisory(&body)?))
                    })
                })
                .collect();
            details.extend(
                requests
                    .into_iter()
                    .filter_map(|job| job.join().ok().flatten()),
            );
        });
    }
    details
}

fn hits(
    packages: &[Package],
    ids_for: &[Vec<String>],
    details: &HashMap<String, Advisory>,
) -> Vec<Hit> {
    let mut out = Vec::new();
    for (pkg, ids) in packages.iter().zip(ids_for.iter()) {
        for id in ids {
            if out.len() == MAX_HITS {
                return out;
            }
            let detail = details.get(id);
            out.push(Hit {
                package: pkg.name.clone(),
                version: pkg.version.clone(),
                ecosystem: pkg.ecosystem.clone(),
                source: pkg.source.clone(),
                id: id.clone(),
                summary: detail.map(|data| data.summary.clone()).unwrap_or_default(),
                severity: detail.map(|data| data.severity.clone()).unwrap_or_default(),
                fixed: detail.map(|data| data.fixes(pkg)).unwrap_or_default(),
                detailed: detail.is_some(),
            });
        }
    }
    out
}
