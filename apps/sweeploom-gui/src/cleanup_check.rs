//! "Clean generated…" on the Explorer selection: the projects under it are checked on demand,
//! and package caches the saved scan already measured join them.

use super::*;
use sweeploom_core::{Candidate, ProcessSnapshot};
use sweeploom_workstation::catalog::Policy;

impl NativeCleanup {
    /// A project check started by a Clean click is running.
    pub(crate) fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// The selection a running check is for.
    pub(crate) fn check_target(&self) -> Option<&[PathBuf]> {
        self.check.as_deref()
    }

    /// The check is over: hand back its selection.
    pub(crate) fn take_check(&mut self) -> Option<Vec<PathBuf>> {
        self.check.take()
    }
}

impl SweepLoomApp {
    /// The projects of the saved scan that `paths` touch and the review knows nothing about.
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
                    .any(|path| path.starts_with(project) || project.starts_with(path))
            })
            .filter(|project| {
                !self
                    .review
                    .iter()
                    .any(|row| row.candidate.path.starts_with(project))
            })
            .cloned()
            .collect()
    }

    /// Clean generated output under `paths`. Projects the review has not seen are checked first,
    /// off the UI thread; the confirmation opens when that check is done.
    pub(crate) fn clean_selection(&mut self, paths: &[PathBuf]) {
        if self.rebuild_rx.is_some() || self.apply_rx.is_some() {
            self.action_message = Some("A cleanup is already running.".into());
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

    /// Package caches the scan measured in full under `paths` that no live process uses.
    pub(crate) fn cache_candidates_for(
        &self,
        paths: &[PathBuf],
        processes: &[ProcessSnapshot],
    ) -> Vec<Candidate> {
        let (Some(report), Some(index)) = (&self.inventory, self.native_cleanup.index()) else {
            return Vec::new();
        };
        let mut out: Vec<Candidate> = Vec::new();
        for item in index.matches.get(&Filter::Packages).into_iter().flatten() {
            let cache = item.policy == Some(Policy::Cache);
            let selected = paths.iter().any(|path| item.path.starts_with(path));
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
    /// project, or a package cache the scan measured.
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
            || self
                .native_cleanup
                .index()
                .and_then(|index| index.matches.get(&Filter::Packages))
                .is_some_and(|list| {
                    list.iter().any(|item| {
                        item.policy == Some(Policy::Cache)
                            && paths.iter().any(|path| item.path.starts_with(path))
                    })
                })
    }
}
