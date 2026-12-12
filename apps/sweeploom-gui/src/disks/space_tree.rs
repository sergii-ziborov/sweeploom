//! The Space map's data: the Explorer scan with a verdict on every folder. Owner: D3.
//!
//! The tree is built once per scan, hint set and volume (see `space::TreeCache`), never per
//! frame. Every node carries its allocated bytes and the verdict of `ease::classify`; the bytes
//! of files that did not become nodes of their own stay with the folder as a "(files)" share,
//! so the class totals add up to the scanned bytes.

use std::path::{Path, PathBuf};

use sweeploom_disks::ease::{self, EaseContext, Hints};
use sweeploom_disks::{KeepWhy, SpaceClass, Verdict, VerdictSource, Volume};
use sweeploom_storage::{DirectoryNode, InventoryReport};

/// One folder or large file of the scan, with its verdict.
#[derive(Clone, Debug)]
pub(in crate::disks) struct SNode {
    /// Last path component, or the drive for the root.
    pub name: String,
    pub path: PathBuf,
    /// The path folded for comparisons: lowercase, `/` separators.
    pub key: String,
    /// Allocated bytes, falling back to logical bytes.
    pub bytes: u64,
    pub is_file: bool,
    pub verdict: Verdict,
    /// Children, largest first.
    pub kids: Vec<SNode>,
}

impl SNode {
    /// Bytes of this node that none of its children account for: loose files.
    pub(in crate::disks) fn leftover(&self) -> u64 {
        let kids: u64 = self.kids.iter().map(|kid| kid.bytes).sum();
        self.bytes.saturating_sub(kids)
    }
}

/// Scanned bytes by class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::disks) struct Totals {
    pub easy: u64,
    pub review: u64,
    pub system: u64,
    pub apps: u64,
    pub yours: u64,
}

impl Totals {
    fn add(&mut self, class: &SpaceClass, bytes: u64) {
        let slot = match class {
            SpaceClass::Easy => &mut self.easy,
            SpaceClass::Keep(KeepWhy::System) => &mut self.system,
            SpaceClass::Keep(KeepWhy::Apps) => &mut self.apps,
            SpaceClass::Keep(KeepWhy::UserData) => &mut self.yours,
            SpaceClass::Review | SpaceClass::Free | SpaceClass::Unmeasured => &mut self.review,
        };
        *slot = slot.saturating_add(bytes);
    }

    /// Every byte the scan saw.
    pub(in crate::disks) fn scanned(&self) -> u64 {
        self.easy + self.review + self.system + self.apps + self.yours
    }
}

/// The classified scan.
#[derive(Clone, Debug)]
pub(in crate::disks) struct SpaceTree {
    pub root: SNode,
    pub totals: Totals,
}

/// Path text folded for comparisons.
pub(in crate::disks) fn fold(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// Last component of a path in either separator style.
pub(in crate::disks) fn name_of(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(&text)
        .to_owned()
}

/// Classify `report` under `hints`.
pub(in crate::disks) fn build(
    report: &InventoryReport,
    hints: &Hints,
    ctx: &EaseContext,
) -> SpaceTree {
    let mut totals = Totals::default();
    let top = Verdict {
        class: SpaceClass::Review,
        reason: "Files at the top of the drive. Check before deleting.".to_owned(),
        source: VerdictSource::Default,
    };
    let root = node(&report.tree, None, Some(top), hints, ctx, &mut totals);
    SpaceTree { root, totals }
}

fn node(
    source: &DirectoryNode,
    parent: Option<&Verdict>,
    fixed: Option<Verdict>,
    hints: &Hints,
    ctx: &EaseContext,
    totals: &mut Totals,
) -> SNode {
    let verdict =
        fixed.unwrap_or_else(|| ease::classify(&source.path, source.category, hints, ctx, parent));
    let kids: Vec<SNode> = source
        .children
        .iter()
        .map(|child| node(child, Some(&verdict), None, hints, ctx, totals))
        .collect();
    let bytes = source.disk_bytes();
    let mut out = SNode {
        name: name_of(&source.path),
        path: source.path.clone(),
        key: fold(&source.path),
        bytes,
        is_file: source.is_file,
        verdict,
        kids,
    };
    out.kids
        .sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    totals.add(&out.verdict.class, out.leftover());
    out
}

/// The node at `target`, walking down from `root`. `None` when the scan has no such folder.
pub(in crate::disks) fn find<'a>(root: &'a SNode, target: &Path) -> Option<&'a SNode> {
    let wanted = fold(target);
    let mut at = root;
    loop {
        if wanted == at.key || wanted.is_empty() {
            return Some(at);
        }
        at = at
            .kids
            .iter()
            .find(|kid| wanted == kid.key || wanted.starts_with(&format!("{}/", kid.key)))?;
    }
}

/// The nodes from `root` down to `target`, root first. Stops where the scan has no such folder.
pub(in crate::disks) fn chain<'a>(root: &'a SNode, target: &Path) -> Vec<&'a SNode> {
    let wanted = fold(target);
    let mut out = vec![root];
    let mut at = root;
    while wanted != at.key && !wanted.is_empty() {
        let next = at
            .kids
            .iter()
            .find(|kid| wanted == kid.key || wanted.starts_with(&format!("{}/", kid.key)));
        let Some(next) = next else {
            break;
        };
        out.push(next);
        at = next;
    }
    out
}
/// A folder worth listing as easy to delete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::disks) struct EasyItem {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub source: VerdictSource,
    pub reason: String,
}

/// The topmost folders classed Easy, largest first, at most `limit`.
pub(in crate::disks) fn easy_items(tree: &SpaceTree, limit: usize) -> Vec<EasyItem> {
    fn walk(node: &SNode, out: &mut Vec<EasyItem>) {
        if node.verdict.class == SpaceClass::Easy {
            if node.bytes > 0 {
                out.push(EasyItem {
                    name: node.name.clone(),
                    path: node.path.clone(),
                    bytes: node.bytes,
                    source: node.verdict.source,
                    reason: node.verdict.reason.clone(),
                });
            }
            return;
        }
        node.kids.iter().for_each(|kid| walk(kid, out));
    }
    let mut out = Vec::new();
    walk(&tree.root, &mut out);
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    out.truncate(limit);
    out
}

/// The summary bar: every class with its bytes, summing to the volume size. Not measured is
/// what the volume says is used minus what the scan saw.
pub(in crate::disks) fn summary(tree: &SpaceTree, volume: &Volume) -> Vec<(SpaceClass, u64)> {
    let t = &tree.totals;
    let used = volume.total.saturating_sub(volume.free);
    vec![
        (SpaceClass::Easy, t.easy),
        (SpaceClass::Review, t.review),
        (SpaceClass::Keep(KeepWhy::System), t.system),
        (SpaceClass::Keep(KeepWhy::Apps), t.apps),
        (SpaceClass::Keep(KeepWhy::UserData), t.yours),
        (SpaceClass::Unmeasured, used.saturating_sub(t.scanned())),
        (SpaceClass::Free, volume.free),
    ]
}
