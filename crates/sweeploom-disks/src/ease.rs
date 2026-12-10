//! Space classification: Easy, Review or Keep. Owner: D3.
//!
//! **Stub.** `classify` answers "Review" for everything until D3 lands the order of section 8.

use std::path::{Path, PathBuf};

use sweeploom_storage::PathCategory;

use crate::model_more::{SpaceClass, Verdict, VerdictSource};
use crate::model_volume::Platform;

/// Class hints from Cleanup, sorted by path, looked up by the longest prefix.
#[derive(Clone, Debug, Default)]
pub struct Hints {
    items: Vec<(PathBuf, SpaceClass, String)>,
}

impl Hints {
    /// Hints from `(path, class, reason)` items.
    #[must_use]
    pub fn new(mut items: Vec<(PathBuf, SpaceClass, String)>) -> Self {
        items.sort_by(|a, b| a.0.cmp(&b.0));
        Self { items }
    }

    /// The deepest hint that covers `path`. Stub: always `None`.
    #[must_use]
    pub fn lookup(&self, _path: &Path) -> Option<&(PathBuf, SpaceClass, String)> {
        None
    }

    /// Number of hints.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// No hints.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Where the paths being classified live, so tests run on any OS with fake paths.
#[derive(Clone, Debug)]
pub struct EaseContext {
    /// Platform rules to apply.
    pub platform: Platform,
    /// Root of the volume being mapped.
    pub volume_root: PathBuf,
    /// The user's home folder.
    pub home: PathBuf,
    /// The Windows folder, when there is one.
    pub system_root: Option<PathBuf>,
    /// The user's temp folder.
    pub temp: PathBuf,
}

/// Class of `path`: hard keep, Cleanup hint, rule, category, parent, default.
#[must_use]
pub fn classify(
    _path: &Path,
    _category: PathCategory,
    _hints: &Hints,
    _ctx: &EaseContext,
    parent: Option<&Verdict>,
) -> Verdict {
    parent.cloned().unwrap_or_else(|| Verdict {
        class: SpaceClass::Review,
        reason: "Not recognized. Check before deleting.".to_owned(),
        source: VerdictSource::Default,
    })
}
