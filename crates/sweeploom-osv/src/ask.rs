//! Ask OSV about exact package versions, then attach summaries for the first ids.
//!
//! A request that fails does not end the check: the packages in it are marked
//! unchecked and the rest carry on. Only a check where no request succeeded is
//! an error.

use std::collections::{HashMap, HashSet};

use crate::advisory::{self, Advisory};
use crate::http;
use crate::model::{Hit, Package, id_ok};
use crate::query::{self, Slot};

/// OSV accepts up to 1000 queries in one `querybatch`.
const BATCH: usize = 500;
const PAGES: usize = 4;
const HYDRATE: usize = 40;
const MAX_HITS: usize = 400;
const QUERYBATCH: &str = "https://api.osv.dev/v1/querybatch";

pub type Post<'a> = &'a (dyn Fn(&str, &str) -> Result<String, String> + Sync);
pub type Get<'a> = &'a (dyn Fn(&str) -> Result<String, String> + Sync);

/// How requests leave the machine. Tests pass fakes, so none touch a network.
pub struct Net<'a> {
    /// `POST url body` returning the reply text.
    pub post: Post<'a>,
    /// `GET url` returning the reply text.
    pub get: Get<'a>,
}

impl Net<'static> {
    pub(crate) fn live() -> Self {
        Self {
            post: &http::post_json,
            get: &http::get,
        }
    }
}

pub(crate) struct Resolved {
    pub hits: Vec<Hit>,
    pub notes: Vec<String>,
    /// Packages whose request failed, so their result is unknown.
    pub unchecked: usize,
}

/// What `fetch_ids` learned, including which requests failed.
struct Fetched {
    found: Vec<Vec<String>>,
    more_pages: bool,
    unchecked: Vec<bool>,
    requests: usize,
    failed: usize,
    first_error: Option<String>,
}

pub(crate) fn resolve(packages: &[Package], net: &Net) -> Result<Resolved, String> {
    let fetched = fetch_ids(packages, net);
    if fetched.requests > 0 && fetched.failed == fetched.requests {
        return Err(fetched
            .first_error
            .unwrap_or_else(|| "OSV request failed".to_owned()));
    }
    let details = hydrate(&fetched.found, net.get);
    let total: usize = fetched.found.iter().map(Vec::len).sum();
    let hits = hits(packages, &fetched.found, &details);
    let unchecked = fetched.unchecked.iter().filter(|&&flag| flag).count();
    let mut notes = Vec::new();
    if fetched.failed > 0 {
        notes.push(format!(
            "{} of {} requests to OSV failed ({}), so {unchecked} of {} package versions were not checked and the result is partial. Run the check again to retry.",
            fetched.failed,
            fetched.requests,
            fetched.first_error.as_deref().unwrap_or("no reason given"),
            packages.len()
        ));
    }
    if total > MAX_HITS || fetched.more_pages {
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
    Ok(Resolved {
        hits,
        notes,
        unchecked,
    })
}

fn fetch_ids(packages: &[Package], net: &Net) -> Fetched {
    let mut fetched = Fetched {
        found: vec![Vec::new(); packages.len()],
        more_pages: false,
        unchecked: vec![false; packages.len()],
        requests: 0,
        failed: 0,
        first_error: None,
    };
    let mut pending: Vec<(usize, Option<String>)> =
        (0..packages.len()).map(|index| (index, None)).collect();
    for _ in 0..PAGES {
        if pending.is_empty() {
            break;
        }
        pending = one_pass(packages, &pending, net, &mut fetched);
    }
    fetched.more_pages = !pending.is_empty();
    fetched
}

fn one_pass(
    packages: &[Package],
    pending: &[(usize, Option<String>)],
    net: &Net,
    fetched: &mut Fetched,
) -> Vec<(usize, Option<String>)> {
    let mut next = Vec::new();
    for chunk in pending.chunks(BATCH) {
        fetched.requests += 1;
        let queries: Vec<(&Package, Option<&str>)> = chunk
            .iter()
            .map(|(index, token)| (&packages[*index], token.as_deref()))
            .collect();
        match batch(&queries, net.post) {
            Ok(slots) => {
                for (slot, (index, _)) in slots.into_iter().zip(chunk.iter()) {
                    keep(&slot, &mut fetched.found[*index]);
                    if let Some(token) = slot.next {
                        next.push((*index, Some(token)));
                    }
                }
            }
            Err(error) => {
                fetched.failed += 1;
                fetched.first_error.get_or_insert(error);
                for (index, _) in chunk {
                    fetched.unchecked[*index] = true;
                }
            }
        }
    }
    next
}

fn batch(queries: &[(&Package, Option<&str>)], post: Post) -> Result<Vec<Slot>, String> {
    let slots = query::parse_batch(&post(QUERYBATCH, &query::body(queries))?)?;
    if slots.len() == queries.len() {
        Ok(slots)
    } else {
        Err("OSV returned a different number of results than queries".to_owned())
    }
}

fn keep(slot: &Slot, into: &mut Vec<String>) {
    for id in &slot.ids {
        if id_ok(id) && !into.iter().any(|have| have == id) {
            into.push(id.clone());
        }
    }
}

fn hydrate(ids_for: &[Vec<String>], get: Get) -> HashMap<String, Advisory> {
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
                .map(|id| scope.spawn(move || Some(((*id).clone(), advisory::fetch(get, id)?))))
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
            if detail.is_some_and(|data| data.withdrawn) {
                continue;
            }
            out.push(Hit {
                package: pkg.name.clone(),
                version: pkg.version.clone(),
                ecosystem: pkg.ecosystem.clone(),
                source: pkg.source.clone(),
                id: id.clone(),
                summary: detail.map(|data| data.summary.clone()).unwrap_or_default(),
                description: detail
                    .map(|data| data.description.clone())
                    .unwrap_or_default(),
                references: detail
                    .map(|data| data.references.clone())
                    .unwrap_or_default(),
                severity: detail.map(|data| data.severity.clone()).unwrap_or_default(),
                cvss: detail.and_then(|data| data.cvss.clone()),
                aliases: detail.map(|data| data.aliases.clone()).unwrap_or_default(),
                published: detail
                    .map(|data| data.published.clone())
                    .unwrap_or_default(),
                modified: detail.map(|data| data.modified.clone()).unwrap_or_default(),
                kind: detail.map(|data| data.kind).unwrap_or_default(),
                fixed: detail.map(|data| data.fixes(pkg)).unwrap_or_default(),
                detailed: detail.is_some(),
                used_in: Vec::new(),
            });
        }
    }
    out
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;
