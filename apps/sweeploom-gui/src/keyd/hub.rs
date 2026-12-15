//! The requests that wait for a person, shared by the pipe threads and the Vault screen.
//!
//! A pipe thread admits a request and blocks in [`Hub::wait`]; the screen lists [`Hub::rows`] and
//! answers with [`Hub::answer`]. Limits: at most [`MAX_PENDING`] requests, each waits at most the
//! hub's timeout (60 s in the app), and [`STRIKES`] denials within [`STRIKE_WINDOW`] for one
//! client image deny that image's requests for [`BACKOFF`] without asking.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sweeploom_vault::ControlOutcome;

/// One request as the pipe delivered it. The Vault screen turns it into its own row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Request {
    /// Id the person approves or denies.
    pub id: String,
    /// `token`, `password` or `passkey`.
    pub op: String,
    /// Vault item name.
    pub name: String,
    /// What the client says the call is for. Free text: never shown as is.
    pub detail: String,
    /// Relying party of a passkey request, a host name (checked by the wire).
    pub rp_id: Option<String>,
    /// Account name of a passkey request.
    pub user_name: Option<String>,
    /// The tie to the requester's vault; an approval must match it.
    pub binding: String,
    /// The client process, from its pipe PID: `name.exe (pid N)`.
    pub process: Option<String>,
}

impl Request {
    /// A request the pipe delivered, from the client `process`.
    pub(crate) fn from_pending(pending: sweeploom_vault::Pending, process: Option<String>) -> Self {
        Self {
            id: pending.id,
            op: pending.op,
            name: pending.name,
            detail: pending.detail,
            rp_id: pending.rp_id,
            user_name: pending.user_name,
            binding: pending.binding,
            process,
        }
    }

    /// This request was bound with `dek`: it comes from the vault `dek` opens.
    pub(crate) fn bound_to(&self, dek: &sweeploom_vault::Dek) -> bool {
        let pending = sweeploom_vault::Pending {
            id: self.id.clone(),
            op: self.op.clone(),
            name: self.name.clone(),
            detail: String::new(),
            rp_id: self.rp_id.clone(),
            user_name: self.user_name.clone(),
            binding: self.binding.clone(),
        };
        pending.bound_to(dek)
    }
}

/// What [`Hub::settle`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settle {
    /// The check held: approved.
    Approved,
    /// The check failed: denied, and counted as a denial of its client.
    Refused,
    /// No such request waits.
    Gone,
}

/// Cards waiting at once.
pub(crate) const MAX_PENDING: usize = 5;
/// How long a request waits for a person in the app.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(60);
/// Denials that start a backoff.
pub(crate) const STRIKES: usize = 3;
/// The window the denials must fall in.
pub(crate) const STRIKE_WINDOW: Duration = Duration::from_secs(60);
/// How long a client image is denied without asking after [`STRIKES`] denials.
pub(crate) const BACKOFF: Duration = Duration::from_secs(300);

/// What [`Hub::admit`] did with a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Admit {
    /// It waits for a person.
    Queued,
    /// Too many wait already, or the id is taken.
    Full,
    /// Its client was denied too often lately.
    Backoff,
}

struct Entry {
    row: Request,
    client: String,
    answer: Option<bool>,
    since: Instant,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    denials: HashMap<String, Vec<Instant>>,
    blocked: HashMap<String, Instant>,
    warning: Option<String>,
}

/// The shared state.
pub(crate) struct Hub {
    state: Mutex<State>,
    changed: Condvar,
    timeout: Duration,
}

impl Hub {
    /// A hub whose requests time out after `timeout`.
    pub(crate) fn new(timeout: Duration) -> Self {
        Self {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            timeout,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `row` from `client` (its image path) unless a limit says no.
    pub(crate) fn admit(&self, row: Request, client: &str, now: Instant) -> Admit {
        let mut state = self.lock();
        state.blocked.retain(|_, until| *until > now);
        if state.blocked.contains_key(client) {
            return Admit::Backoff;
        }
        if state.entries.len() >= MAX_PENDING || state.entries.iter().any(|e| e.row.id == row.id) {
            return Admit::Full;
        }
        state.entries.push(Entry {
            row,
            client: client.to_owned(),
            answer: None,
            since: now,
        });
        drop(state);
        self.changed.notify_all();
        Admit::Queued
    }

    /// Block until a person answers `id` or the timeout passes. The request is gone afterwards.
    pub(crate) fn wait(&self, id: &str) -> ControlOutcome {
        let deadline = Instant::now() + self.timeout;
        let mut state = self.lock();
        loop {
            let Some(at) = state.entries.iter().position(|e| e.row.id == id) else {
                return ControlOutcome::Denied;
            };
            if let Some(approve) = state.entries[at].answer {
                state.entries.remove(at);
                return if approve {
                    ControlOutcome::Approved
                } else {
                    ControlOutcome::Denied
                };
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                state.entries.remove(at);
                drop(state);
                self.changed.notify_all();
                return ControlOutcome::Timeout;
            }
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Answer `id`. False when no such request waits (gone, timed out, or answered already).
    pub(crate) fn answer(&self, id: &str, approve: bool, now: Instant) -> bool {
        self.settle(id, |_| approve, now) != Settle::Gone
    }

    /// Approve `id` when `check` holds for it, else deny it (a denial of its client). The check
    /// runs under the lock, so the request it saw is the one answered.
    pub(crate) fn settle(
        &self,
        id: &str,
        check: impl FnOnce(&Request) -> bool,
        now: Instant,
    ) -> Settle {
        let mut state = self.lock();
        let Some(entry) = state
            .entries
            .iter_mut()
            .find(|e| e.row.id == id && e.answer.is_none())
        else {
            return Settle::Gone;
        };
        let approve = check(&entry.row);
        entry.answer = Some(approve);
        let client = entry.client.clone();
        if !approve {
            let strikes = state.denials.entry(client.clone()).or_default();
            strikes.retain(|at| now.saturating_duration_since(*at) < STRIKE_WINDOW);
            strikes.push(now);
            if strikes.len() >= STRIKES {
                state.denials.remove(&client);
                state.blocked.insert(client, now + BACKOFF);
            }
        }
        drop(state);
        self.changed.notify_all();
        if approve {
            Settle::Approved
        } else {
            Settle::Refused
        }
    }

    /// The requests a person can still answer, oldest first.
    pub(crate) fn rows(&self) -> Vec<Request> {
        self.listing(Instant::now())
            .into_iter()
            .map(|(row, _)| row)
            .collect()
    }

    /// The requests a person can still answer with how long each has waited, oldest first.
    pub(crate) fn listing(&self, now: Instant) -> Vec<(Request, Duration)> {
        self.lock()
            .entries
            .iter()
            .filter(|e| e.answer.is_none())
            .map(|e| (e.row.clone(), now.saturating_duration_since(e.since)))
            .collect()
    }

    /// One request a person can still answer.
    pub(crate) fn row(&self, id: &str) -> Option<Request> {
        self.rows().into_iter().find(|row| row.id == id)
    }

    /// Remember why the pipe does not run, for the banner.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn set_warning(&self, text: impl Into<String>) {
        self.lock().warning = Some(text.into());
    }

    /// Why the pipe does not run, if it does not.
    pub(crate) fn warning(&self) -> Option<String> {
        self.lock().warning.clone()
    }
}

#[cfg(test)]
#[path = "hub_tests.rs"]
mod tests;
