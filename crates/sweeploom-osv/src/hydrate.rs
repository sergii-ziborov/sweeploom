//! Fetch the advisory bodies the cache does not hold, eight at a time, up to a
//! cap per run. Ids left over are fetched by the next run: what was fetched
//! stays in the cache.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::advisory::{self, Advisory};
use crate::ask::Net;
use crate::cache::OsvCache;

const PARALLEL: usize = 8;

/// What one hydration pass did.
#[derive(Default)]
pub(crate) struct Hydrated {
    /// Requests sent.
    pub requests: usize,
    /// Ids that needed a fetch but were over the cap or came after a stop.
    pub deferred: usize,
}

pub(crate) fn hydrate(
    ids: &[String],
    cache: &mut OsvCache,
    seen_modified: &HashMap<String, String>,
    max_requests: usize,
    net: &Net,
    stop: &AtomicBool,
    now: u64,
) -> Hydrated {
    let needed: Vec<&String> = ids
        .iter()
        .filter(|id| {
            cache
                .fresh_advisory(id, now, seen_modified.get(*id).map(String::as_str))
                .is_none()
        })
        .collect();
    let mut done = Hydrated::default();
    let take = needed.len().min(max_requests);
    for group in needed[..take].chunks(PARALLEL) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let fetched = fetch_group(group, net);
        done.requests += group.len();
        for advisory in fetched.into_iter().flatten() {
            cache.put_advisory(advisory, now);
        }
    }
    done.deferred = needed.len() - done.requests;
    done
}

fn fetch_group(group: &[&String], net: &Net) -> Vec<Option<Advisory>> {
    let get = net.get;
    std::thread::scope(|scope| {
        let jobs: Vec<_> = group
            .iter()
            .map(|id| scope.spawn(move || advisory::fetch(get, id)))
            .collect();
        jobs.into_iter()
            .map(|job| job.join().ok().flatten())
            .collect()
    })
}
