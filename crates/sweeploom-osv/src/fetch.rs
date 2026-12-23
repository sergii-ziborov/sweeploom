//! Many package versions to OSV ids: batches of 500, two requests at a time,
//! each retried once, and a batch that still fails is recorded and skipped.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::ask::Net;
use crate::model::{PkgKey, id_ok};
use crate::query::{self, Slot};

const BATCH: usize = 500;
const PAGES: usize = 4;
const WORKERS: usize = 2;
const QUERYBATCH: &str = "https://api.osv.dev/v1/querybatch";

/// Request limits for one run.
pub(crate) struct Limits<'a> {
    pub max_posts: usize,
    pub retry_delay: Duration,
    pub stop: &'a AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// Nothing came back for this key yet.
    Waiting,
    /// OSV answered, and every page it had was read (or the page limit hit).
    Answered,
    /// A request for this key failed, or was never sent.
    Failed,
}

/// What `fetch` learned. `ids` and `state` are indexed like the keys.
pub(crate) struct Fetched {
    pub ids: Vec<Vec<String>>,
    pub state: Vec<State>,
    /// Latest `modified` OSV reported for each id.
    pub modified: HashMap<String, String>,
    pub posts: usize,
    pub failed_batches: usize,
    /// Batches never sent, because the run was stopped or out of requests.
    pub skipped_batches: usize,
    pub more_pages: bool,
    pub first_error: Option<String>,
}

enum Sent {
    Slots(Vec<Slot>),
    Failed(String),
    Skipped,
}

pub(crate) fn fetch(keys: &[&PkgKey], net: &Net, limits: &Limits) -> Fetched {
    let mut out = Fetched {
        ids: vec![Vec::new(); keys.len()],
        state: vec![State::Waiting; keys.len()],
        modified: HashMap::new(),
        posts: 0,
        failed_batches: 0,
        skipped_batches: 0,
        more_pages: false,
        first_error: None,
    };
    let posts = AtomicUsize::new(0);
    let mut pending: Vec<(usize, Option<String>)> =
        (0..keys.len()).map(|index| (index, None)).collect();
    for _ in 0..PAGES {
        if pending.is_empty() {
            break;
        }
        pending = one_pass(keys, &pending, net, limits, &posts, &mut out);
    }
    out.more_pages = !pending.is_empty();
    out.posts = posts.load(Ordering::Relaxed);
    for state in &mut out.state {
        if *state == State::Waiting {
            *state = State::Answered;
        }
    }
    out
}

fn one_pass(
    keys: &[&PkgKey],
    pending: &[(usize, Option<String>)],
    net: &Net,
    limits: &Limits,
    posts: &AtomicUsize,
    out: &mut Fetched,
) -> Vec<(usize, Option<String>)> {
    let chunks: Vec<&[(usize, Option<String>)]> = pending.chunks(BATCH).collect();
    let sent = run_chunks(&chunks, keys, net, limits, posts);
    let mut next = Vec::new();
    for (chunk, sent) in chunks.iter().zip(sent) {
        match sent {
            Sent::Slots(slots) => {
                for (slot, (index, _)) in slots.into_iter().zip(chunk.iter()) {
                    for id in slot.ids.iter().filter(|id| id_ok(id)) {
                        if !out.ids[*index].contains(id) {
                            out.ids[*index].push(id.clone());
                        }
                    }
                    out.modified.extend(slot.modified);
                    if let Some(token) = slot.next {
                        next.push((*index, Some(token)));
                    }
                }
            }
            Sent::Failed(error) => {
                out.failed_batches += 1;
                out.first_error.get_or_insert(error);
                mark_failed(chunk, &mut out.state);
            }
            Sent::Skipped => {
                out.skipped_batches += 1;
                mark_failed(chunk, &mut out.state);
            }
        }
    }
    next
}

fn mark_failed(chunk: &[(usize, Option<String>)], state: &mut [State]) {
    for (index, _) in chunk {
        state[*index] = State::Failed;
    }
}

/// Send the chunks with up to [`WORKERS`] requests in flight. The answers come
/// back in chunk order.
fn run_chunks(
    chunks: &[&[(usize, Option<String>)]],
    keys: &[&PkgKey],
    net: &Net,
    limits: &Limits,
    posts: &AtomicUsize,
) -> Vec<Sent> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Sent)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(chunks.len()) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(chunk) = chunks.get(index) else {
                        break;
                    };
                    let sent = send(chunk, keys, net, limits, posts);
                    if let Ok(mut done) = done.lock() {
                        done.push((index, sent));
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_default();
    done.sort_by_key(|(index, _)| *index);
    let mut sent: Vec<Sent> = done.into_iter().map(|(_, sent)| sent).collect();
    // A worker that panicked leaves a hole: its chunk counts as failed.
    while sent.len() < chunks.len() {
        sent.push(Sent::Failed("an OSV request thread failed".to_owned()));
    }
    sent
}

fn send(
    chunk: &[(usize, Option<String>)],
    keys: &[&PkgKey],
    net: &Net,
    limits: &Limits,
    posts: &AtomicUsize,
) -> Sent {
    let queries: Vec<(&PkgKey, Option<&str>)> = chunk
        .iter()
        .map(|(index, token)| (keys[*index], token.as_deref()))
        .collect();
    let body = query::body(&queries);
    let mut last = String::new();
    for attempt in 0..2 {
        if limits.stop.load(Ordering::Relaxed) || !take_post(posts, limits.max_posts) {
            return if attempt == 0 {
                Sent::Skipped
            } else {
                Sent::Failed(last)
            };
        }
        match (net.post)(QUERYBATCH, &body).and_then(|text| query::parse_batch(&text)) {
            Ok(slots) if slots.len() == queries.len() => return Sent::Slots(slots),
            Ok(_) => last = "OSV returned a different number of results than queries".to_owned(),
            Err(error) => last = error,
        }
        if attempt == 0 {
            pause(limits.retry_delay, limits.stop);
        }
    }
    Sent::Failed(last)
}

fn take_post(posts: &AtomicUsize, max: usize) -> bool {
    let mut used = posts.load(Ordering::Relaxed);
    loop {
        if used >= max {
            return false;
        }
        match posts.compare_exchange_weak(used, used + 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(current) => used = current,
        }
    }
}

/// Wait `delay`, but wake early when the run is stopped.
fn pause(delay: Duration, stop: &AtomicBool) {
    let start = Instant::now();
    while start.elapsed() < delay && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50).min(delay));
    }
}
