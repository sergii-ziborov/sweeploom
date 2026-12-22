//! The project check behind Clean generated, off the UI thread.

use std::path::PathBuf;

use super::*;

impl SweepLoomApp {
    /// Size the generated folders of just these projects. Nothing is discovered: a Clean click on
    /// an Explorer selection checks the projects under it before it asks for confirmation.
    pub fn check_projects(&mut self, projects: Vec<PathBuf>) {
        let processes = crate::rewind::live_processes(self).unwrap_or_default();
        let noun = if projects.len() == 1 {
            "project"
        } else {
            "projects"
        };
        self.action_message = Some(format!(
            "Checking {} {noun} before cleaning\u{2026}",
            projects.len()
        ));
        self.rebuild_rx = Some(crate::scan_job::spawn_review(
            false,
            None,
            projects,
            None,
            processes,
            self.locations.clone(),
        ));
    }
}
