//! What a confirmation asks about, and the content the dialog shows for it.

use std::path::PathBuf;

use sweeploom_core::Candidate;
use sweeploom_exec::TrashTarget;

use super::sizes::{Size, Sizes};
use crate::icons::TabGlyph;

/// What the user is being asked to confirm.
pub(super) enum Pending {
    Clean(Vec<Candidate>),
    Trash(Vec<TrashTarget>, Sizes),
}

/// Everything the dialog shows; built each frame from [`Pending`].
pub(super) struct Dialog {
    pub title: String,
    pub explainer: String,
    pub glyph: TabGlyph,
    pub confirm: String,
    pub rows: Vec<(PathBuf, Size)>,
}

pub(super) enum Outcome {
    Open,
    Confirm,
    Cancel,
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
                    rows: items
                        .iter()
                        .map(|item| {
                            let bytes = item.allocated_bytes.unwrap_or(item.logical_bytes);
                            (item.path.clone(), Size::Known(bytes))
                        })
                        .collect(),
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
                        rows: items
                            .iter()
                            .map(|item| item.path.clone())
                            .zip(sizes.slots.iter().copied())
                            .collect(),
                    },
                    busy,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
