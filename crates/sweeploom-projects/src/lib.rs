//! Project registry: every code project this PC has seen, where it is now, and what happened
//! to it. No GUI and no network.
//!
//! - [`group`] turns per-directory facts from a walk into one [`Grouped`] project per repo root
//!   (nested repos are separate projects with a parent; members are capped).
//! - [`enrich`] adds the identity (normalized remote, lazy root commit) and the volume.
//! - [`observe`] is the only way the registry changes from a scan: it applies an
//!   [`Observation`] (found projects plus the subtrees it covered and whether each subtree was
//!   complete) and runs the state machine Present / Missing / Deleted / Unreachable, with
//!   automatic re-link of moved projects only for a unique identity match inside a time window.
//! - [`forget`], [`forget_and_ignore`], [`pin`], [`relink`] and [`prune`] are the user actions.
//! - [`load`] and [`save`] keep `projects.json` in the per-PC local directory ([`local_dir`]).
//!
//! Safety rules the state machine keeps:
//! - Absence from an incomplete scan never makes a project Missing; only a failed `stat` of the
//!   project path does.
//! - A project whose volume is not mounted (or a different volume sits at its mount root) is
//!   Unreachable, never Missing or Deleted.
//! - Missing becomes Deleted only after a complete scan of a subtree that holds the old path,
//!   finished after the project went Missing, or after `missing_days` with the volume mounted.

mod actions;
mod group;
mod identity;
mod identity_git;
mod kind;
mod merge;
mod merge_moves;
mod merge_presence;
mod model;
mod observation;
mod paths;
mod probe;
mod store;

pub use actions::{
    RelinkError, forget, forget_and_ignore, is_ignored, pin, prune, relink, unignore,
};
pub use group::{Bounds, DirFacts, Grouped, enrich, group};
pub use identity::{
    Identity, choose_remote, fnv64, lock_sig, manifest_fp, normalize_remote, remote_urls,
};
pub use identity_git::{read_identity, root_commit};
pub use kind::Kind;
pub use merge::{Change, Outcome, observe};
pub use model::{
    Event, EventKind, LockRef, Member, MissingWhy, PastPath, Project, ProjectKey, Registry, State,
    VERSION, Why,
};
pub use observation::{Covered, Found, Observation, Policy, Source, VolumeHint};
pub use paths::{is_under, rel_path, same_path};
pub use probe::{FsProbe, Probe, VolumeState};
pub use store::{FILE, LoadNote, Loaded, load, local_dir, local_dir_from, save};

/// Members kept per project; the rest set `members_truncated`.
pub const MAX_MEMBERS: usize = 200;
/// Events kept per project (oldest dropped first).
pub const MAX_EVENTS: usize = 32;
/// Past paths kept per project (oldest dropped first).
pub const MAX_PAST_PATHS: usize = 8;
/// Coverage records kept in the registry (one per root, newest kept).
pub const MAX_COVERAGE: usize = 64;
/// Ignored paths kept.
pub const MAX_IGNORED: usize = 1000;
/// Re-link suggestions kept on a Missing project.
pub const MAX_SUGGEST: usize = 8;
/// Nested marker directories under a root without git become members up to this depth.
pub const MEMBER_DEPTH: usize = 6;
/// Seconds in a day.
pub const DAY: u64 = 86_400;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod tests_actions;
#[cfg(test)]
mod tests_group;
#[cfg(test)]
mod tests_identity;
#[cfg(test)]
mod tests_identity_git;
#[cfg(test)]
mod tests_merge;
#[cfg(test)]
mod tests_merge_members;
#[cfg(test)]
mod tests_merge_volume;
#[cfg(test)]
mod tests_moves;
#[cfg(test)]
mod tests_store;
