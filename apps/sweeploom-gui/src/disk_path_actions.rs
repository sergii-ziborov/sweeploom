//! Path actions shared by Explorer, Map and Cleanup.
use std::path::PathBuf;

use sweeploom_core::Candidate;

use super::{PathAction, can_clean, fs, selection};
use crate::app::SweepLoomApp;

impl SweepLoomApp {
    pub(crate) fn clean_candidates_for(&self, paths: &[PathBuf]) -> Vec<Candidate> {
        let ai = self
            .ai_offers
            .iter()
            .flatten()
            .flat_map(|offer| offer.entries.iter().map(|entry| &entry.candidate));
        selection::top_level(
            self.review
                .iter()
                .map(|row| &row.candidate)
                .chain(ai)
                .filter(|candidate| {
                    can_clean(candidate) && selection::under(&candidate.path, paths)
                })
                .cloned()
                .collect(),
        )
    }

    pub(crate) fn path_action(&mut self, action: PathAction) {
        match action {
            PathAction::Finder(path) => self.reveal_paths(&[path]),
            PathAction::Clean(path) => {
                let found = self.clean_candidates_for(std::slice::from_ref(&path));
                if found.is_empty() {
                    self.action_message = Some(self.nothing_to_clean(&[path]));
                } else {
                    self.request_clean(found);
                }
            }
            PathAction::Trash(path) => self.request_trash(&[path]),
            PathAction::Delete(path) => self.request_delete(&[path]),
        }
    }

    pub(crate) fn reveal_paths(&mut self, paths: &[PathBuf]) {
        self.action_message = Some(match fs::reveal(paths) {
            Ok(()) => format!(
                "Showing {} item(s) in {}.",
                paths.len(),
                crate::platform::file_manager()
            ),
            Err(error) => format!("Could not open file manager: {error}"),
        });
    }
}
