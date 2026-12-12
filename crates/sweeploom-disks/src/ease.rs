//! Space classification: Easy, Review or Keep. Owner: D3.
//!
//! [`classify`] answers in the order of section 8 of the spec; the first step that matches wins:
//! hard keep, Cleanup hints, path rules, path category, the parent's verdict, then Review.
//! Everything is pure and works on path text, so the tests run on any OS with fake paths. Paths
//! are split on both `/` and `\` and compared without case.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sweeploom_storage::PathCategory;

use crate::ease_rules::{self, Parts};
use crate::model_more::{KeepWhy, SpaceClass, Verdict, VerdictSource};
use crate::model_volume::Platform;

/// Class hints from Cleanup, sorted by path, looked up by the longest prefix.
#[derive(Clone, Debug, Default)]
pub struct Hints {
    items: Vec<(PathBuf, SpaceClass, String)>,
    /// Folded path text of each item, to its index in `items`.
    index: HashMap<String, usize>,
}

/// Path text folded for lookups: `/` separators, lowercase, no trailing separator.
fn fold(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/").to_lowercase();
    text.trim_end_matches('/').to_owned()
}

impl Hints {
    /// Hints from `(path, class, reason)` items. When two items share a path the last one wins.
    #[must_use]
    pub fn new(mut items: Vec<(PathBuf, SpaceClass, String)>) -> Self {
        items.sort_by(|a, b| a.0.cmp(&b.0));
        let index = items
            .iter()
            .enumerate()
            .map(|(at, item)| (fold(&item.0), at))
            .collect();
        Self { items, index }
    }

    /// The deepest hint that covers `path`: the hint's own path or any folder above `path`.
    #[must_use]
    pub fn lookup(&self, path: &Path) -> Option<&(PathBuf, SpaceClass, String)> {
        if self.items.is_empty() {
            return None;
        }
        let mut key = fold(path);
        loop {
            if let Some(&at) = self.index.get(&key) {
                return self.items.get(at);
            }
            let cut = key.rfind('/')?;
            key.truncate(cut);
        }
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

fn verdict(class: SpaceClass, reason: &str, source: VerdictSource) -> Verdict {
    Verdict {
        class,
        reason: reason.to_owned(),
        source,
    }
}

/// Step 4: the scan's own category of the folder name.
fn by_category(category: PathCategory) -> Option<Verdict> {
    let (class, reason) = match category {
        PathCategory::Generated => (SpaceClass::Easy, "Build output, rebuilt on demand."),
        PathCategory::Dependencies => (
            SpaceClass::Easy,
            "Dependencies, reinstalled by the package manager.",
        ),
        PathCategory::Cache => (SpaceClass::Easy, "Cache. It fills again when needed."),
        PathCategory::UserData => (SpaceClass::Keep(KeepWhy::UserData), "Your files."),
        PathCategory::Source => (SpaceClass::Keep(KeepWhy::UserData), "Source code."),
        PathCategory::Unknown => return None,
    };
    Some(verdict(class, reason, VerdictSource::Category))
}

/// Class of `path`: hard keep, Cleanup hint, rule, category, parent, default.
#[must_use]
pub fn classify(
    path: &Path,
    category: PathCategory,
    hints: &Hints,
    ctx: &EaseContext,
    parent: Option<&Verdict>,
) -> Verdict {
    let parts = Parts::new(ctx, path);
    if let Some(reason) = ease_rules::hard_keep(&parts) {
        let class = SpaceClass::Keep(KeepWhy::System);
        return verdict(class, reason, VerdictSource::HardRule);
    }
    if let Some((_, class, reason)) = hints.lookup(path) {
        return verdict(*class, reason, VerdictSource::Cleanup);
    }
    if let Some((class, reason)) = ease_rules::rule_for(&parts) {
        return verdict(class, reason, VerdictSource::Rule);
    }
    if let Some(found) = by_category(category) {
        return found;
    }
    if let Some(parent) = parent {
        return verdict(parent.class, &parent.reason, VerdictSource::Parent);
    }
    verdict(
        SpaceClass::Review,
        "Not recognized. Check before deleting.",
        VerdictSource::Default,
    )
}

#[cfg(test)]
#[path = "ease_tests.rs"]
mod tests;
