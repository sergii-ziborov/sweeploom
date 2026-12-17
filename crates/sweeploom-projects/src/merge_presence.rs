//! Re-checking known projects during [`crate::observe`], and confirming Missing as Deleted.

use std::collections::HashSet;

use crate::merge::{Pass, set_state};
use crate::model::{MissingWhy, Project, ProjectKey, Registry, State, Why};
use crate::observation::{Covered, Observation};
use crate::paths::is_under;
use crate::probe::{Probe, VolumeState, nearest_existing};

/// Re-check known entries below the observed subtrees (or all of them). Returns the keys
/// confirmed Missing with their volume mounted.
pub(crate) fn examine_all(
    reg: &mut Registry,
    subtrees: &[Covered],
    all: bool,
    probe: &dyn Probe,
    pass: &mut Pass,
) -> HashSet<ProjectKey> {
    let mut confirmed = HashSet::new();
    for p in &mut reg.projects {
        if pass.touched.contains(&p.key) || p.state == State::Deleted {
            continue;
        }
        if !all && !subtrees.iter().any(|c| is_under(&p.path, &c.root)) {
            continue;
        }
        let Some(to) = examine(p, probe) else {
            continue;
        };
        if matches!(to, State::Missing(_)) {
            confirmed.insert(p.key);
        }
        if let Some(kind) = set_state(p, to, pass.now) {
            pass.event(p, kind);
        }
    }
    confirmed
}

/// The state the evidence supports, or `None` when it cannot be told now.
fn examine(p: &Project, probe: &dyn Probe) -> Option<State> {
    if let Some(hint) = &p.volume {
        match probe.volume_state(hint) {
            VolumeState::Mounted => {}
            VolumeState::Absent => return Some(State::Unreachable(Why::DriveAbsent)),
            VolumeState::Unknown => return None,
        }
    }
    match probe.exists(&p.path) {
        Err(_) => Some(State::Unreachable(Why::NoAccess)),
        Ok(true) => Some(match probe.is_project(&p.path) {
            Ok(true) => State::Present,
            Ok(false) => State::Missing(MissingWhy::NotAProject),
            Err(_) => State::Unreachable(Why::NoAccess),
        }),
        Ok(false) => {
            if let Some(hint) = &p.volume {
                let ancestor = nearest_existing(probe, &p.path)?;
                if !probe.volume_of(&ancestor)?.same_volume(hint) {
                    return Some(State::Unreachable(Why::DriveAbsent));
                }
            }
            Some(State::Missing(MissingWhy::Gone))
        }
    }
}

/// Missing entries confirmed this pass become Deleted when a complete subtree holding their
/// path finished after they went Missing, or when they have been Missing for `missing_days`.
pub(crate) fn confirm_deleted(
    reg: &mut Registry,
    obs: &Observation,
    confirmed: &HashSet<ProjectKey>,
    pass: &mut Pass,
) {
    let aged_after = obs.policy.missing_days * crate::DAY;
    for p in &mut reg.projects {
        if !confirmed.contains(&p.key) || !matches!(p.state, State::Missing(_)) {
            continue;
        }
        let covered = obs
            .subtrees
            .iter()
            .any(|c| c.complete && c.finished_at > p.state_since && is_under(&p.path, &c.root));
        let aged = p
            .missing_since
            .is_some_and(|t| obs.now.saturating_sub(t) >= aged_after);
        if (covered || aged)
            && let Some(kind) = set_state(p, State::Deleted, obs.now)
        {
            pass.event(p, kind);
        }
    }
}
