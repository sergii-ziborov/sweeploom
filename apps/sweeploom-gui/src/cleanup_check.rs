//! "Clean generated…" on the Explorer selection: the projects under it are checked again on
//! every click, and the package and cache folders the saved scan already measured join them.

use super::*;
use sweeploom_core::{Candidate, ProcessSnapshot};
use sweeploom_storage::path_is_under;
use sweeploom_workstation::catalog::Policy;

/// A Clean click that would check more projects than this asks first: that is a long walk.
pub(crate) const ASK_ABOVE: usize = 8;

impl NativeCleanup {
    /// A project check started by a Clean click is running.
    pub(crate) fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// The check is over: hand back its selection.
    pub(crate) fn take_check(&mut self) -> Option<Vec<PathBuf>> {
        self.check.take()
    }

    /// A broad Clean click waiting for a yes: its selection and how many projects it covers.
    pub(crate) fn broad_check(&self) -> Option<(&[PathBuf], usize)> {
        self.broad
            .as_ref()
            .map(|(paths, count)| (paths.as_slice(), *count))
    }

    /// The user declined the broad check.
    pub(crate) fn decline_broad(&mut self) {
        self.broad = None;
    }
}

impl SweepLoomApp {
    /// The projects of the saved scan that `paths` touch. Every click checks them again: a
    /// verdict from an earlier click (a dirty tree, a running build) may be out of date.
    pub(crate) fn projects_to_check(&self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let Some(report) = &self.inventory else {
            return Vec::new();
        };
        report
            .projects
            .iter()
            .filter(|project| {
                paths
                    .iter()
                    .any(|path| path_is_under(path, project) || path_is_under(project, path))
            })
            .cloned()
            .collect()
    }

    /// Clean generated output under `paths`. The projects under it are checked first, off the UI
    /// thread; the confirmation opens when that check is done. A selection that covers many
    /// projects asks before it starts that walk.
    pub(crate) fn clean_selection(&mut self, paths: &[PathBuf]) {
        let count = self.projects_to_check(paths).len();
        if count > ASK_ABOVE && !self.busy_for_clean() {
            self.native_cleanup.broad = Some((paths.to_vec(), count));
            return;
        }
        self.start_clean(paths);
    }

    /// The user said yes to checking a broad selection.
    pub(crate) fn confirm_broad_check(&mut self) {
        if let Some((paths, _)) = self.native_cleanup.broad.take() {
            self.start_clean(&paths);
        }
    }

    fn busy_for_clean(&mut self) -> bool {
        let busy = self.rebuild_rx.is_some() || self.apply_rx.is_some();
        if busy {
            self.action_message = Some("A cleanup is already running.".into());
        }
        busy
    }

    fn start_clean(&mut self, paths: &[PathBuf]) {
        self.native_cleanup.broad = None;
        if self.busy_for_clean() {
            return;
        }
        let projects = self.projects_to_check(paths);
        if projects.is_empty() {
            self.finish_clean(paths);
            return;
        }
        self.native_cleanup.check = Some(paths.to_vec());
        self.check_projects(projects);
    }

    /// The check is done: open the confirmation, or say why nothing can be cleaned.
    pub(crate) fn finish_clean(&mut self, paths: &[PathBuf]) {
        let Some(processes) = crate::rewind::live_processes(self) else {
            self.action_message =
                Some("Process evidence is unavailable. Refresh and try again.".into());
            return;
        };
        let mut found = self.clean_candidates_for(paths);
        found.extend(self.cache_candidates_for(paths, &processes));
        if found.is_empty() {
            self.action_message = Some(self.nothing_to_clean(paths));
        } else {
            self.request_clean(found);
        }
    }

    /// Package and other cache folders the scan measured in full under `paths` that no live
    /// process uses.
    pub(crate) fn cache_candidates_for(
        &self,
        paths: &[PathBuf],
        processes: &[ProcessSnapshot],
    ) -> Vec<Candidate> {
        let (Some(report), Some(index)) = (&self.inventory, self.native_cleanup.index()) else {
            return Vec::new();
        };
        let mut out: Vec<Candidate> = Vec::new();
        for item in cache_matches(index) {
            let cache = item.policy == Some(Policy::Cache);
            let selected = paths.iter().any(|path| path_is_under(&item.path, path));
            let used = processes
                .iter()
                .any(|process| process.uses_path(&item.path));
            if !cache || !selected || used {
                continue;
            }
            if let Some(node) = report.node(&item.path)
                && let Some(candidate) = scanned_cache_candidate(node, out.len())
            {
                out.push(candidate);
            }
        }
        out
    }

    /// True when `paths` hold something a Clean click could offer: generated output under a
    /// project, or a package or other cache the scan measured.
    pub(crate) fn clean_possible(&self, paths: &[PathBuf]) -> bool {
        let Some(report) = &self.inventory else {
            return false;
        };
        let under_project = report.projects.iter().any(|project| {
            paths
                .iter()
                .any(|path| path.starts_with(project) || project.starts_with(path))
        });
        under_project
            || !self.clean_candidates_for(paths).is_empty()
            || self.native_cleanup.index().is_some_and(|index| {
                cache_matches(index).any(|item| {
                    item.policy == Some(Policy::Cache)
                        && paths.iter().any(|path| path_is_under(&item.path, path))
                })
            })
    }
}

/// The matches a Clean click may offer as caches: the Packages and Caches chips.
fn cache_matches(
    index: &crate::screens::explorer_filter::FilterIndex,
) -> impl Iterator<Item = &crate::screens::explorer_filter::Match> {
    [Filter::Packages, Filter::Caches]
        .into_iter()
        .flat_map(|filter| index.matches.get(&filter).into_iter().flatten())
}
