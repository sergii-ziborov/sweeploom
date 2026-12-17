//! Ask OSV about many package versions at once, for a whole machine of
//! projects, and keep going when a request fails.
//!
//! The caller passes the distinct `ecosystem + name + version` keys of all its
//! projects and gets back which advisory ids each key has. Which project uses
//! a key is the caller's business: nothing but the three fields is sent.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::advisory::Advisory;
use crate::ask::Net;
use crate::cache::{OsvCache, now_secs};
use crate::fetch::{self, Limits, State};
use crate::hydrate;
use crate::model::{PkgKey, name_ok, version_ok};

/// What one run may spend.
#[derive(Clone, Debug)]
pub struct Budget {
    /// The most distinct package versions looked at. The rest are skipped.
    pub max_keys: usize,
    /// The most `querybatch` requests, retries and further pages included.
    pub max_posts: usize,
    /// The most advisory bodies fetched. Leftovers wait for the next run.
    pub max_hydrate: usize,
    /// How long to wait before the one retry of a failed request.
    pub retry_delay: Duration,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_keys: 20_000,
            max_posts: 200,
            max_hydrate: 300,
            retry_delay: Duration::from_secs(2),
        }
    }
}

/// The answer for a set of package versions.
#[derive(Clone, Debug, Default)]
pub struct QueryOutcome {
    /// Advisory ids per package version, withdrawn ones removed. A key with an
    /// empty list was checked and is clean. A key that is absent has no answer
    /// at all: see `unchecked`.
    pub by_key: HashMap<PkgKey, Vec<String>>,
    /// The advisories behind those ids. An id with no entry could not be
    /// fetched yet.
    pub advisories: HashMap<String, Advisory>,
    /// Seconds since the epoch at which OSV last confirmed each key in
    /// `by_key`. Older than 24 h means a cached answer that could not be
    /// refreshed.
    pub checked_at: HashMap<PkgKey, u64>,
    /// Package versions with no answer, fresh or cached.
    pub unchecked: Vec<PkgKey>,
    /// Package versions answered from the cache with no request.
    pub cached: usize,
    /// `querybatch` requests sent, retries included.
    pub requests: usize,
    /// Requests that failed twice.
    pub failed_batches: usize,
    /// Ids in `by_key` with no entry in `advisories`: not fetched yet, or the
    /// fetch failed.
    pub unhydrated: usize,
    /// Some package versions were not checked, or only a cached answer older
    /// than 24 h is available for them. `notes` say why.
    pub partial: bool,
    /// What was skipped, what failed, and any cap.
    pub notes: Vec<String>,
}

/// Look up `keys` at OSV, using and updating `cache`. Setting `stop` ends the
/// run after the requests in flight.
pub fn query(
    keys: &[PkgKey],
    cache: &mut OsvCache,
    budget: &Budget,
    stop: &AtomicBool,
) -> QueryOutcome {
    query_with(keys, cache, budget, stop, &Net::live(), now_secs())
}

/// [`query`] over `net`, with the clock given. Tests and callers that already
/// hold a transport use this, so no request has to leave the machine.
pub fn query_with(
    keys: &[PkgKey],
    cache: &mut OsvCache,
    budget: &Budget,
    stop: &AtomicBool,
    net: &Net,
    now: u64,
) -> QueryOutcome {
    let mut out = QueryOutcome::default();
    let keys = distinct(keys, budget.max_keys, &mut out);
    let mut ask: Vec<&PkgKey> = Vec::new();
    for key in keys {
        if let Some((ids, at)) = cache.fresh_ids(key, now) {
            out.by_key.insert(key.clone(), ids.to_vec());
            out.checked_at.insert(key.clone(), at);
            out.cached += 1;
        } else {
            ask.push(key);
        }
    }
    let limits = Limits {
        max_posts: budget.max_posts,
        retry_delay: budget.retry_delay,
        stop,
    };
    let fetched = fetch::fetch(&ask, net, &limits);
    out.requests = fetched.posts;
    out.failed_batches = fetched.failed_batches;
    let mut stale = 0;
    for (index, key) in ask.iter().enumerate() {
        if fetched.state[index] == State::Answered {
            let ids = fetched.ids[index].clone();
            out.by_key.insert((*key).clone(), ids.clone());
            out.checked_at.insert((*key).clone(), now);
            cache.put_ids((*key).clone(), ids, now);
        } else if let Some((ids, at)) = cache.any_ids(key) {
            out.by_key.insert((*key).clone(), ids.to_vec());
            out.checked_at.insert((*key).clone(), at);
            stale += 1;
        } else {
            out.unchecked.push((*key).clone());
        }
    }
    let mut ids: Vec<String> = out.by_key.values().flatten().cloned().collect();
    ids.sort();
    ids.dedup();
    let hydrated = hydrate::hydrate(
        &ids,
        cache,
        &fetched.modified,
        budget.max_hydrate,
        net,
        stop,
        now,
    );
    attach(&ids, cache, &mut out);
    out.partial |= stale > 0 || !out.unchecked.is_empty();
    notes(&mut out, &fetched, stale, hydrated.deferred, budget);
    out
}

/// Distinct, valid keys in the order given, at most `max`.
fn distinct<'a>(keys: &'a [PkgKey], max: usize, out: &mut QueryOutcome) -> Vec<&'a PkgKey> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    let mut over = 0;
    for key in keys {
        if !name_ok(&key.name) || !version_ok(&key.version) || key.ecosystem.is_empty() {
            continue;
        }
        if !seen.insert(key) {
            continue;
        }
        if kept.len() < max {
            kept.push(key);
        } else {
            over += 1;
        }
    }
    if over > 0 {
        out.partial = true;
        out.notes.push(format!(
            "Only the first {max} of {} package versions were checked; {over} were skipped.",
            kept.len() + over
        ));
    }
    kept
}

/// Fill `advisories` from the cache, drop withdrawn ids, count what is missing.
fn attach(ids: &[String], cache: &OsvCache, out: &mut QueryOutcome) {
    let mut withdrawn = HashSet::new();
    for id in ids {
        match cache.any_advisory(id) {
            Some(advisory) if advisory.withdrawn => {
                withdrawn.insert(id.clone());
            }
            Some(advisory) => {
                out.advisories.insert(id.clone(), advisory.clone());
            }
            None => out.unhydrated += 1,
        }
    }
    if !withdrawn.is_empty() {
        for list in out.by_key.values_mut() {
            list.retain(|id| !withdrawn.contains(id));
        }
    }
}

fn notes(
    out: &mut QueryOutcome,
    fetched: &fetch::Fetched,
    stale: usize,
    deferred: usize,
    budget: &Budget,
) {
    let not_checked = out.unchecked.len() + stale;
    if fetched.failed_batches > 0 {
        out.notes.push(format!(
            "{} requests to OSV failed ({}), so {not_checked} package versions were not refreshed and the result is partial. Run the check again to retry.",
            fetched.failed_batches,
            fetched.first_error.as_deref().unwrap_or("no reason given"),
        ));
    }
    if fetched.skipped_batches > 0 {
        out.notes.push(format!(
            "{} batches were not sent because the run was stopped or reached its limit of {} requests, so {not_checked} package versions were not refreshed. Run the check again to continue.",
            fetched.skipped_batches, budget.max_posts
        ));
    }
    if fetched.more_pages {
        out.notes.push(
            "Some advisories were omitted because the OSV result limit was reached.".to_owned(),
        );
    }
    if deferred > 0 {
        out.notes.push(format!(
            "{deferred} advisory details will be fetched on the next run."
        ));
    }
}

#[cfg(test)]
#[path = "scale_cache_tests.rs"]
mod cache_tests;
#[cfg(test)]
#[path = "scale_tests.rs"]
mod tests;
