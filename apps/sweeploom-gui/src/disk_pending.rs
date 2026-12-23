//! What a confirmation asks about, and the content the dialog shows for it.

use std::path::PathBuf;

use sweeploom_core::{Candidate, CandidateOwner, Warning};
use sweeploom_exec::{DeleteMode, DeleteTarget, ProcessLock, TrashTarget};

use super::sizes::{Size, Sizes};
use crate::icons::TabGlyph;

/// What the user is being asked to confirm.
pub(super) enum Pending {
    Clean(Vec<Candidate>),
    Trash(Vec<TrashTarget>, Sizes),
    Delete {
        targets: Vec<DeleteTarget>,
        sizes: Sizes,
        mode: DeleteMode,
        notes: Vec<String>,
    },
    Unlock {
        targets: Vec<DeleteTarget>,
        lockers: Vec<ProcessLock>,
        mode: DeleteMode,
        notes: Vec<String>,
    },
}

/// Everything the dialog shows; built each frame from [`Pending`].
pub(super) struct Dialog {
    pub title: String,
    pub explainer: String,
    pub glyph: TabGlyph,
    pub confirm: String,
    /// Cautions to read before confirming, such as uncommitted changes in a project.
    pub notes: Vec<String>,
    pub rows: Vec<(PathBuf, Size)>,
    pub danger: bool,
    pub delete_mode: Option<DeleteMode>,
}

pub(super) enum Outcome {
    Open,
    Confirm,
    Cancel,
    Mode(DeleteMode),
}

impl Pending {
    /// The dialog's content. Polls the size worker; true while it still runs.
    pub(super) fn dialog(&mut self) -> (Dialog, bool) {
        match self {
            Self::Clean(items) => (
                Dialog {
                    title: "Delete generated files".to_owned(),
                    explainer: "Permanently deletes these generated files; they will need rebuilding. Safety checks run again first.".to_owned(),
                    glyph: TabGlyph::Alert,
                    confirm: "Delete generated files".to_owned(),
                    notes: clean_notes(items),
                    rows: items
                        .iter()
                        .map(|item| {
                            let bytes = item.allocated_bytes.unwrap_or(item.logical_bytes);
                            (item.path.clone(), Size::Known(bytes))
                        })
                        .collect(),
                    danger: false,
                    delete_mode: None,
                },
                false,
            ),
            Self::Trash(items, sizes) => {
                let busy = sizes.poll();
                (
                    Dialog {
                        title: format!("Move to {}", crate::platform::trash_name()),
                        explainer: crate::platform::trash_explainer(crate::platform::NOW),
                        glyph: TabGlyph::Trash,
                        confirm: format!("Move to {}", crate::platform::trash_name()),
                        notes: Vec::new(),
                        rows: items
                            .iter()
                            .map(|item| item.path.clone())
                            .zip(sizes.slots.iter().copied())
                            .collect(),
                        danger: false,
                        delete_mode: None,
                    },
                    busy,
                )
            }
            Self::Delete {
                targets,
                sizes,
                mode,
                notes,
            } => {
                let busy = sizes.poll();
                (
                    Dialog {
                        title: "Permanently delete selected items?".to_owned(),
                        explainer: permanent_explainer(crate::platform::trash_name()),
                        glyph: TabGlyph::Alert,
                        confirm: "Permanently delete".to_owned(),
                        notes: notes.clone(),
                        rows: targets
                            .iter()
                            .map(|item| item.path.clone())
                            .zip(sizes.slots.iter().copied())
                            .collect(),
                        danger: true,
                        delete_mode: Some(*mode),
                    },
                    busy,
                )
            }
            Self::Unlock {
                targets,
                lockers,
                mode,
                notes,
            } => {
                let process_notes = lockers
                    .iter()
                    .map(|lock| format!("{} (PID {})", lock.name, lock.key.pid))
                    .chain(notes.iter().cloned())
                    .collect();
                (
                    Dialog {
                        title: "Stop processes and retry?".to_owned(),
                        explainer: "These processes hold files that could not be deleted. Stopping them may lose unsaved work. Deletion resumes only after they stop.".to_owned(),
                        glyph: TabGlyph::Alert,
                        confirm: "Stop processes and delete".to_owned(),
                        notes: process_notes,
                        rows: targets
                            .iter()
                            .map(|item| (item.path.clone(), Size::Unknown))
                            .collect(),
                        danger: true,
                        delete_mode: Some(*mode),
                    },
                    false,
                )
            }
        }
    }
}

fn permanent_explainer(bin: &str) -> String {
    format!(
        "Deletes the selected files and folders without the {bin}. This cannot be undone. Standard uses one walk; Fast uses up to four workers."
    )
}

/// One sentence per project and Git caution, so the user reads what a dirty
/// worktree means before confirming. Output is regenerable; source is not touched.
fn clean_notes(items: &[Candidate]) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    for item in items {
        let project = match &item.owner {
            CandidateOwner::Project(id) => id.0.file_name().map_or_else(
                || "The project".to_owned(),
                |name| name.to_string_lossy().into_owned(),
            ),
            _ => "The project".to_owned(),
        };
        for warning in &item.safety.warnings {
            let git = matches!(
                warning,
                Warning::UncommittedChanges(_)
                    | Warning::DirtyGitWorktree
                    | Warning::GitStateUnknown
            );
            let text = warning.note(&project);
            if git && !notes.contains(&text) {
                notes.push(text);
            }
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanent_confirmation_uses_the_platform_bin_name() {
        let explainer = permanent_explainer("Trash");
        assert!(explainer.contains("without the Trash"));
        assert!(!explainer.contains("Recycle Bin"));
    }

    #[test]
    fn a_trash_confirmation_names_the_bin_and_lists_each_item_with_its_size() {
        let home = std::env::temp_dir().join(format!("sweeploom-pending-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join("old.zip");
        std::fs::write(&file, b"zip").unwrap();
        let target = sweeploom_exec::prepare_trash(&file, &home).unwrap();
        let mut pending = Pending::Trash(vec![target], Sizes::known([1_000_000]));
        let (dialog, busy) = pending.dialog();
        assert!(!busy);
        assert_eq!(
            dialog.title,
            format!("Move to {}", crate::platform::trash_name())
        );
        assert_eq!(dialog.confirm, dialog.title);
        assert!(dialog.explainer.contains(crate::platform::trash_name()));
        assert_eq!(dialog.rows.len(), 1);
        assert_eq!(dialog.rows[0].1, Size::Known(1_000_000));
        assert!(dialog.rows[0].0.ends_with("old.zip"));
        std::fs::remove_dir_all(home).unwrap();
    }

    fn generated(project: &str, warnings: Vec<Warning>) -> Candidate {
        let mut safety = sweeploom_core::SafetyAssessment::safe();
        safety.warnings = warnings;
        Candidate {
            id: sweeploom_core::CandidateId(1),
            kind: sweeploom_core::CandidateKind::BuildArtifact,
            owner: CandidateOwner::Project(sweeploom_core::ProjectId(
                PathBuf::from("/dev").join(project),
            )),
            path: PathBuf::from("/dev").join(project).join("target"),
            logical_bytes: 4_100_000_000,
            allocated_bytes: None,
            file_count: 1,
            activity: sweeploom_core::ActivityEvidence::default(),
            safety,
            rebuild: sweeploom_core::RebuildAssessment::default(),
            deletion: sweeploom_core::DeletionStrategy::PermanentGenerated,
            evidence: Vec::new(),
            user_policy: sweeploom_core::UserPolicy::Default,
        }
    }

    #[test]
    fn a_clean_confirmation_tells_the_user_what_the_dirty_worktree_means() {
        let item = generated("weavatrix-rust", vec![Warning::UncommittedChanges(69)]);
        let (dialog, busy) = Pending::Clean(vec![item]).dialog();
        assert!(!busy);
        assert_eq!(
            dialog.notes,
            [
                "weavatrix-rust has 69 uncommitted changes. Build output is regenerable; your source files are not touched."
            ]
        );
        assert_eq!(dialog.confirm, "Delete generated files");
    }

    #[test]
    fn a_clean_confirmation_without_cautions_has_no_notes_and_each_project_speaks_once() {
        let (plain, _) = Pending::Clean(vec![generated("a", Vec::new())]).dialog();
        assert!(plain.notes.is_empty());
        let twice = vec![
            generated("a", vec![Warning::UncommittedChanges(2)]),
            generated("a", vec![Warning::UncommittedChanges(2)]),
            generated("b", vec![Warning::GitStateUnknown]),
        ];
        let (dialog, _) = Pending::Clean(twice).dialog();
        assert_eq!(dialog.notes.len(), 2);
        assert!(dialog.notes[1].starts_with("b: Git state could not be read"));
    }

    #[test]
    fn permanent_confirmation_defaults_to_standard_and_names_irreversibility() {
        let home =
            std::env::temp_dir().join(format!("sweeploom-delete-dialog-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let path = home.join("old.bin");
        std::fs::write(&path, b"old").unwrap();
        let target = sweeploom_exec::prepare_delete(&path, &home).unwrap();
        let mut pending = Pending::Delete {
            targets: vec![target],
            sizes: Sizes::known([3]),
            mode: sweeploom_exec::DeleteMode::Standard,
            notes: Vec::new(),
        };
        let (dialog, busy) = pending.dialog();
        assert!(!busy);
        assert_eq!(
            dialog.delete_mode,
            Some(sweeploom_exec::DeleteMode::Standard)
        );
        assert!(dialog.explainer.contains("cannot be undone"));
        assert!(dialog.confirm.contains("Permanently delete"));
        assert!(dialog.danger);
        std::fs::remove_dir_all(home).unwrap();
    }
}
