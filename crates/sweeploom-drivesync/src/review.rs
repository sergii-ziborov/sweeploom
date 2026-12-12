//! Review gates (B.4.2, B.4.4, B.4.8 #8 and #9), totals and the free-space check (B.4.6).

use std::path::Path;

use crate::SyncError;
use crate::fs::TargetFs;
use crate::types::{Action, Mode, ReviewReason, Totals};

/// Head room the free-space check adds: 64 MiB.
pub(crate) const HEADROOM: u64 = 64 * 1024 * 1024;

/// Counts the review rules look at.
pub(crate) struct Counts {
    pub mode: Mode,
    /// The manifest was missing, corrupt or rebuilt.
    pub fresh: bool,
    /// A Mirror run already completed on this manifest.
    pub mirrored: bool,
    pub source_files: usize,
    pub target_files: usize,
    pub manifest_files: usize,
    /// Manifest entries whose source file is gone.
    pub lost: usize,
}

/// Why the plan needs a person first, most serious reason first.
pub(crate) fn review(c: &Counts, totals: &Totals) -> Option<ReviewReason> {
    if c.source_files == 0 && c.target_files > 0 {
        return Some(ReviewReason::EmptySource);
    }
    if !c.fresh && c.target_files > 0 && c.manifest_files > 0 && c.lost * 2 > c.manifest_files {
        return Some(ReviewReason::ManyDeletes {
            files: c.lost,
            pct: pct(c.lost, c.manifest_files),
        });
    }
    if c.mode == Mode::Mirror && c.fresh {
        return Some(ReviewReason::ManifestMissing);
    }
    if c.mode == Mode::Mirror && !c.mirrored {
        return Some(ReviewReason::FirstMirror);
    }
    let changed = totals.update_files + totals.conflicts + totals.delete_files;
    let base = c.source_files.max(c.manifest_files).max(1);
    if changed >= 50 && changed * 10 > base * 3 {
        return Some(ReviewReason::ManyChanges {
            files: changed,
            pct: pct(changed, base),
        });
    }
    None
}

fn pct(part: usize, whole: usize) -> u8 {
    u8::try_from((part * 100 / whole.max(1)).min(100)).unwrap_or(100)
}

/// Totals of a list of actions.
pub(crate) fn totals(actions: &[Action]) -> Totals {
    let mut t = Totals::default();
    for a in actions {
        match a {
            Action::Copy { size, .. } => {
                t.copy_files += 1;
                t.copy_bytes += size;
            }
            Action::Update { size, .. } => {
                t.update_files += 1;
                t.update_bytes += size;
            }
            Action::Conflict { .. } => t.conflicts += 1,
            Action::Delete { .. } => t.delete_files += 1,
            Action::Skip { .. } => t.skipped += 1,
            Action::MkDir { .. } | Action::CaseRename { .. } => {}
        }
    }
    t
}

/// `NoSpace` unless the volume has `needed + 64 MiB` free. Asks the nearest existing folder.
pub(crate) fn check_space(fs: &dyn TargetFs, at: &Path, needed: u64) -> Result<(), SyncError> {
    let needed = needed.saturating_add(HEADROOM);
    let mut cur = Some(at);
    while let Some(p) = cur {
        if let Ok(free) = fs.free_space(p) {
            return if free < needed {
                Err(SyncError::NoSpace { needed, free })
            } else {
                Ok(())
            };
        }
        cur = p.parent();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(mode: Mode) -> Counts {
        Counts {
            mode,
            fresh: false,
            mirrored: true,
            source_files: 100,
            target_files: 100,
            manifest_files: 100,
            lost: 0,
        }
    }

    #[test]
    fn review_rules_in_order() {
        let none = Totals::default();
        assert_eq!(review(&counts(Mode::Copy), &none), None);
        let empty = Counts {
            source_files: 0,
            ..counts(Mode::Copy)
        };
        assert_eq!(review(&empty, &none), Some(ReviewReason::EmptySource));
        let lost = Counts {
            lost: 51,
            source_files: 49,
            ..counts(Mode::Mirror)
        };
        assert_eq!(
            review(&lost, &none),
            Some(ReviewReason::ManyDeletes { files: 51, pct: 51 })
        );
        let half = Counts {
            lost: 50,
            ..counts(Mode::Mirror)
        };
        assert_eq!(review(&half, &none), None);
        let fresh = Counts {
            fresh: true,
            ..counts(Mode::Mirror)
        };
        assert_eq!(review(&fresh, &none), Some(ReviewReason::ManifestMissing));
        let first = Counts {
            mirrored: false,
            ..counts(Mode::Mirror)
        };
        assert_eq!(review(&first, &none), Some(ReviewReason::FirstMirror));
        let many = Totals {
            update_files: 31,
            ..Totals::default()
        };
        let c200 = Counts {
            source_files: 200,
            manifest_files: 200,
            ..counts(Mode::Copy)
        };
        assert_eq!(review(&c200, &many), None, "fewer than 50 files");
        let many = Totals {
            update_files: 40,
            conflicts: 10,
            delete_files: 11,
            ..Totals::default()
        };
        assert_eq!(
            review(&c200, &many),
            Some(ReviewReason::ManyChanges { files: 61, pct: 30 })
        );
        let c100 = counts(Mode::Copy);
        assert_eq!(
            review(&c100, &many),
            Some(ReviewReason::ManyChanges { files: 61, pct: 61 })
        );
    }
}
