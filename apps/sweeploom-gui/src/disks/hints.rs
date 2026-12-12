//! Cleanup's opinions as space-class hints, and the files the map job places. Owner: D3.
//!
//! Hints come from the review rows (`SafetyLevel`) and from the native Cleanup items (the first
//! word of their status). They are rebuilt only when the scan, the review rows or the native
//! listing change, never per frame (section 8 of the spec).

use std::path::{Path, PathBuf};

use sweeploom_core::SafetyLevel;
use sweeploom_dev::ReviewRow;
use sweeploom_disks::ease::{EaseContext, Hints};
use sweeploom_disks::{KeepWhy, Platform, SampleInput, SpaceClass, VerdictSource, VolumeId};

use crate::app::SweepLoomApp;
use crate::disks::space::tree::{self, SNode, SpaceTree};

/// Hints and what they were built from.
pub(in crate::disks) struct HintsCache {
    /// Scan stamp, review row count, native item count.
    pub key: (Option<u64>, usize, usize),
    pub hints: Hints,
    /// Counts up every rebuild, so caches built from the hints know when to rebuild too.
    pub stamp: u64,
    native_checked: f64,
}

/// Class and one sentence for a review row's safety level.
fn level_class(level: SafetyLevel) -> SpaceClass {
    match level {
        SafetyLevel::Safe | SafetyLevel::LowRisk => SpaceClass::Easy,
        SafetyLevel::Review => SpaceClass::Review,
        SafetyLevel::Dangerous | SafetyLevel::Blocked => SpaceClass::Keep(KeepWhy::UserData),
    }
}

/// Hints from the review rows: Safe and LowRisk are Easy, Review is Review, Dangerous and
/// Blocked are Keep.
pub(in crate::disks) fn from_review(rows: &[ReviewRow]) -> Vec<(PathBuf, SpaceClass, String)> {
    rows.iter()
        .map(|row| {
            let candidate = &row.candidate;
            (
                candidate.path.clone(),
                level_class(candidate.safety.level),
                format!("Cleanup: {}", row.title),
            )
        })
        .collect()
}

/// Class and sentence for the verdict word of a native Cleanup item.
pub(in crate::disks) fn word_class(word: &str) -> Option<(SpaceClass, &'static str)> {
    Some(match word {
        "Suggested" => (SpaceClass::Easy, "Cleanup suggests removing it."),
        "Safe" => (SpaceClass::Easy, "Cleanup: safe to remove."),
        "Unused" => (SpaceClass::Easy, "Cleanup: unused."),
        "Review" => (SpaceClass::Review, "Cleanup: review first."),
        "Stale" => (SpaceClass::Review, "Cleanup: stale, review first."),
        "Old" => (SpaceClass::Review, "Cleanup: old, review first."),
        "Keep" => (SpaceClass::Keep(KeepWhy::Apps), "Cleanup: keep."),
        "In use" => (SpaceClass::Keep(KeepWhy::Apps), "Cleanup: in use."),
        "Protected" => (SpaceClass::Keep(KeepWhy::Apps), "Cleanup: protected."),
        "Booted" => (SpaceClass::Keep(KeepWhy::Apps), "Cleanup: booted, in use."),
        _ => return None,
    })
}

/// Hints from native Cleanup items: `(path, bytes, verdict word)`.
pub(in crate::disks) fn from_verdicts(
    items: &[(PathBuf, u64, &'static str)],
) -> Vec<(PathBuf, SpaceClass, String)> {
    items
        .iter()
        .filter_map(|(path, _, word)| {
            let (class, reason) = word_class(word)?;
            Some((path.clone(), class, reason.to_owned()))
        })
        .collect()
}

/// Every hint Cleanup has right now.
pub(in crate::disks) fn build(app: &SweepLoomApp) -> Hints {
    let mut items = from_review(&app.review);
    items.extend(from_verdicts(&app.native_cleanup.verdict_paths()));
    Hints::new(items)
}

/// Rebuild the hints when the scan, the review rows or the native listing changed. The native
/// listing is counted at most every two seconds.
pub(in crate::disks) fn ensure(app: &mut SweepLoomApp, now: f64) {
    let (native, checked) = match app.disks.ui.hints.as_ref() {
        Some(cache) if now - cache.native_checked < 2.0 => (cache.key.2, cache.native_checked),
        _ => (app.native_cleanup.verdict_paths().len(), now),
    };
    let key = (app.inventory_at, app.review.len(), native);
    if let Some(cache) = app.disks.ui.hints.as_mut()
        && cache.key == key
    {
        cache.native_checked = checked;
        return;
    }
    let stamp = app
        .disks
        .ui
        .hints
        .as_ref()
        .map_or(1, |cache| cache.stamp + 1);
    let hints = build(app);
    app.disks.ui.hints = Some(HintsCache {
        key,
        hints,
        stamp,
        native_checked: checked,
    });
}

/// How `ease::classify` sees the machine: the platform, the volume, the home and temp folders.
pub(in crate::disks) fn context(app: &SweepLoomApp, root: &Path) -> EaseContext {
    let platform = crate::disks::platform();
    let (home, temp) = match &app.disks.ui.fake_home {
        Some(home) => (home.clone(), home.join("AppData\\Local\\Temp")),
        None => (app.locations.home.clone(), app.locations.temp.clone()),
    };
    EaseContext {
        platform,
        volume_root: root.to_path_buf(),
        home,
        system_root: (platform == Platform::Windows).then(|| root.join("Windows")),
        temp,
    }
}

/// The files the map job places for `volume`: the largest files of the scan, some folders Easy
/// to delete and some to review. `None` without a scan of that volume.
pub(in crate::disks) fn sample_input(app: &SweepLoomApp, volume: &VolumeId) -> Option<SampleInput> {
    let snapshot = app.disks.data.snapshot()?;
    let found = crate::disks::view_state::volumes(snapshot)
        .into_iter()
        .find(|item| &item.volume.id == volume)?;
    let root = crate::disks::view_state::root_of(found.volume)?;
    let report = app
        .inventory
        .as_ref()
        .filter(|report| crate::disks::view_state::same_root(&report.root, &root))?;
    let hints = app
        .disks
        .ui
        .hints
        .as_ref()
        .map_or_else(|| build(app), |cache| cache.hints.clone());
    let tree = tree::build(report, &hints, &context(app, &root));
    Some(roots_of(&tree, volume))
}

/// Largest files first (150), then up to five folders Easy to delete and two to review.
pub(in crate::disks) fn roots_of(tree: &SpaceTree, volume: &VolumeId) -> SampleInput {
    let (mut files, mut easy, mut review) = (Vec::new(), Vec::new(), Vec::new());
    files_of(&tree.root, &mut files);
    for kid in &tree.root.kids {
        folders_of(kid, &mut easy, &mut review);
    }
    let largest = |list: &mut Vec<&SNode>, keep: usize| {
        list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
        list.truncate(keep);
    };
    largest(&mut files, 150);
    largest(&mut easy, 5);
    largest(&mut review, 2);
    let roots = files
        .into_iter()
        .chain(easy)
        .chain(review)
        .map(|node| (node.path.clone(), node.verdict.class, node.bytes))
        .collect();
    SampleInput {
        volume: volume.clone(),
        roots,
    }
}

/// Every large file the scan made a node of.
fn files_of<'a>(node: &'a SNode, out: &mut Vec<&'a SNode>) {
    if node.is_file && node.bytes > 0 {
        out.push(node);
    }
    node.kids.iter().for_each(|kid| files_of(kid, out));
}

/// The topmost folders classed Easy and Review.
fn folders_of<'a>(node: &'a SNode, easy: &mut Vec<&'a SNode>, review: &mut Vec<&'a SNode>) {
    if node.is_file || node.bytes == 0 {
        return;
    }
    match node.verdict.class {
        SpaceClass::Easy => {
            easy.push(node);
            return;
        }
        SpaceClass::Review if node.verdict.source != VerdictSource::Parent => review.push(node),
        _ => {}
    }
    node.kids
        .iter()
        .for_each(|kid| folders_of(kid, easy, review));
}
