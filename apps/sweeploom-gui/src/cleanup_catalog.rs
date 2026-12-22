//! The storage catalog lives in `sweeploom-workstation`, shared with library callers.
//! Each catalog section is one Cleanup tab here.
use super::super::Pane;
use sweeploom_workstation::catalog::Section;
pub(super) use sweeploom_workstation::catalog::{Policy, Rule};

/// The catalog of this host. Tests see the whole catalog, so the macOS layouts they build
/// are listed on every OS; `for_host` has its own test in the workstation crate.
#[cfg(not(test))]
pub(super) use sweeploom_workstation::catalog::for_host;

#[cfg(test)]
pub(super) fn for_host() -> impl Iterator<Item = &'static Rule> {
    sweeploom_workstation::catalog::RULES.iter()
}

/// The Cleanup tab that lists a catalog location.
pub(super) fn pane(rule: &Rule) -> Pane {
    match rule.section {
        Section::Caches => Pane::Caches,
        Section::Models => Pane::Models,
        Section::Data => Pane::Data,
    }
}
