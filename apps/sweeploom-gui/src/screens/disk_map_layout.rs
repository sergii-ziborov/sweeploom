//! Sunburst layout: which arcs exist and where they sit. Pure, no egui.
//!
//! Every ring fills its parent exactly: the first child starts where the parent starts, the
//! last one ends where it ends, and the boundaries in between are shared by neighbours, so
//! the painter never has to patch gaps or overlaps.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use sweeploom_storage::DirectoryNode;

#[path = "disk_map_shape.rs"]
mod shape;
pub(crate) use shape::{breadcrumbs, caption, find, hit, radii, root_label};
use shape::{compact, family_bytes, name_of};

/// How an arc is drawn and what it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A folder (or a chain of folders merged into one arc).
    Folder,
    /// Files that sit directly in the parent.
    Files,
    /// Many small items merged.
    Other,
    /// Free space of the volume.
    Free,
    /// Space the volume reports used that the scan did not read.
    Unread,
}

/// What to lay out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Opts {
    /// Rings around the hole: 3, or 4 on a big map.
    pub rings: usize,
    /// Arcs narrower than this (radians) are merged into Other.
    pub min_sweep: f32,
    /// Most folder arcs under one parent.
    pub max_children: usize,
    /// `(total, available)` bytes of the volume when the scan root is the whole volume.
    pub volume: Option<(u64, u64)>,
}

impl Opts {
    /// Options for a map of `radius` pixels.
    pub(crate) fn for_radius(radius: f32, volume: Option<(u64, u64)>) -> Self {
        Self {
            rings: if radius > 260.0 { 4 } else { 3 },
            min_sweep: TAU / 360.0,
            max_children: 24,
            volume,
        }
    }
}

/// One arc of one ring.
#[derive(Clone, Debug)]
pub(crate) struct Arc {
    pub ring: usize,
    pub start: f32,
    pub end: f32,
    /// Where a click goes: the deepest folder of a merged chain.
    pub path: Option<PathBuf>,
    pub label: String,
    pub bytes: u64,
    pub files: u64,
    pub kind: Kind,
    pub hue: usize,
    /// Index of the arc this one sits on, in the ring below.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the layout tests walk the tree by it")
    )]
    pub parent: Option<usize>,
}

/// The whole map.
#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub centre: PathBuf,
    pub centre_label: String,
    pub centre_bytes: u64,
    pub arcs: Vec<Arc>,
    /// Free space and unread space share the first ring with the folders.
    pub mixed: bool,
}

/// Lay out `node` as the hole and its descendants as rings.
pub(crate) fn layout(node: &DirectoryNode, opts: &Opts) -> Layout {
    let scanned = node.disk_bytes();
    let start = -FRAC_PI_2;
    let (folder_end, mixed) = volume_end(scanned, opts.volume, start);
    let (inner, chain) = if mixed {
        (node, String::new())
    } else {
        compact(node, TAU, opts.min_sweep)
    };
    let mut out = Layout {
        centre: node.path.clone(),
        centre_label: format!("{}{chain}", root_label(&node.path)),
        centre_bytes: scanned,
        arcs: Vec::new(),
        mixed,
    };
    if scanned == 0 {
        return out;
    }
    let mut cx = Cx {
        opts,
        arcs: Vec::new(),
    };
    cx.place(inner, 0, (start, folder_end), None);
    if mixed {
        cx.volume_arcs(scanned, start, folder_end);
    }
    out.arcs = cx.arcs;
    out
}

/// End angle of the folders, and whether Free / Not read arcs follow them.
fn volume_end(scanned: u64, volume: Option<(u64, u64)>, start: f32) -> (f32, bool) {
    match volume {
        Some((total, available))
            if total > 0 && available <= total && scanned.saturating_add(available) <= total =>
        {
            let end = f64::from(start) + f64::from(TAU) * scanned as f64 / total as f64;
            (end as f32, true)
        }
        _ => (start + TAU, false),
    }
}

/// `weights.len() + 1` boundaries from `start` to `end`; the last is `end` exactly.
fn bounds(start: f32, end: f32, weights: &[u64]) -> Vec<f32> {
    let total: u64 = weights.iter().sum();
    let mut out = Vec::with_capacity(weights.len() + 1);
    out.push(start);
    let mut sum = 0_u64;
    for (index, weight) in weights.iter().enumerate() {
        sum = sum.saturating_add(*weight);
        if index + 1 == weights.len() || total == 0 {
            out.push(end);
        } else {
            let at = f64::from(start) + f64::from(end - start) * sum as f64 / total as f64;
            out.push((at as f32).clamp(start, end));
        }
    }
    out
}

struct Cx<'a> {
    opts: &'a Opts,
    arcs: Vec<Arc>,
}

/// One planned arc before its angles are known.
struct Item<'a> {
    kind: Kind,
    bytes: u64,
    files: u64,
    label: String,
    node: Option<&'a DirectoryNode>,
}

impl<'a> Cx<'a> {
    fn place(
        &mut self,
        node: &'a DirectoryNode,
        ring: usize,
        span: (f32, f32),
        parent: Option<(usize, usize)>,
    ) {
        let items = self.plan(node, span.1 - span.0);
        let weights: Vec<u64> = items.iter().map(|item| item.bytes).collect();
        let edges = bounds(span.0, span.1, &weights);
        for (index, item) in items.into_iter().enumerate() {
            let (start, end) = (edges[index], edges[index + 1]);
            let hue = parent.map_or(self.arcs.iter().filter(|arc| arc.ring == 0).count(), |p| {
                p.1
            });
            let (path, label, below) = match item.node {
                Some(child) => {
                    let (deep, chain) = compact(child, end - start, self.opts.min_sweep);
                    (
                        Some(deep.path.clone()),
                        format!("{}{chain}", item.label),
                        Some(deep),
                    )
                }
                None => (None, item.label, None),
            };
            let at = self.arcs.len();
            self.arcs.push(Arc {
                ring,
                start,
                end,
                path,
                label,
                bytes: item.bytes,
                files: item.files,
                kind: item.kind,
                hue,
                parent: parent.map(|p| p.0),
            });
            if let Some(deep) = below
                && ring + 1 < self.opts.rings
                && !deep.children.is_empty()
            {
                self.place(deep, ring + 1, (start, end), Some((at, hue)));
            }
        }
    }

    /// Folders big enough to see, then Files, then everything small merged into Other.
    fn plan(&self, node: &'a DirectoryNode, sweep: f32) -> Vec<Item<'a>> {
        let total = family_bytes(node).max(1);
        let share = |bytes: u64| sweep * bytes as f32 / total as f32;
        let mut children: Vec<&DirectoryNode> = node
            .children
            .iter()
            .filter(|child| child.disk_bytes() > 0)
            .collect();
        children.sort_by(|left, right| {
            right
                .disk_bytes()
                .cmp(&left.disk_bytes())
                .then_with(|| left.path.cmp(&right.path))
        });
        let listed: u64 = children.iter().map(|child| child.disk_bytes()).sum();
        let mut loose = node.disk_bytes().saturating_sub(listed);
        let mut items = Vec::new();
        let (mut other, mut count, mut other_files) = (0_u64, 0_usize, 0_u64);
        for child in children {
            let bytes = child.disk_bytes();
            if items.len() < self.opts.max_children && share(bytes) >= self.opts.min_sweep {
                items.push(Item {
                    kind: Kind::Folder,
                    bytes,
                    files: child.files,
                    label: name_of(&child.path),
                    node: Some(child),
                });
            } else {
                other = other.saturating_add(bytes);
                other_files = other_files.saturating_add(child.files);
                count += 1;
            }
        }
        if loose > 0 && share(loose) >= self.opts.min_sweep {
            items.push(Item {
                kind: Kind::Files,
                bytes: loose,
                files: 0,
                label: "Files".to_owned(),
                node: None,
            });
            loose = 0;
        }
        other = other.saturating_add(loose);
        if other > 0 {
            let label = if count == 0 {
                "Other".to_owned()
            } else {
                format!("Other ({count} items)")
            };
            items.push(Item {
                kind: Kind::Other,
                bytes: other,
                files: other_files,
                label,
                node: None,
            });
        }
        items
    }

    /// Not read, then Free, from the end of the folders to the end of the circle.
    fn volume_arcs(&mut self, scanned: u64, from: f32, folder_end: f32) {
        let Some((total, available)) = self.opts.volume else {
            return;
        };
        let unread = total.saturating_sub(available).saturating_sub(scanned);
        let mut items = Vec::new();
        if unread > 0 {
            items.push((Kind::Unread, "Not read", unread));
        }
        items.push((Kind::Free, "Free", available));
        let weights: Vec<u64> = items.iter().map(|item| item.2).collect();
        let edges = bounds(folder_end, from + TAU, &weights);
        for (index, (kind, label, bytes)) in items.into_iter().enumerate() {
            self.arcs.push(Arc {
                ring: 0,
                start: edges[index],
                end: edges[index + 1],
                path: None,
                label: label.to_owned(),
                bytes,
                files: 0,
                kind,
                hue: 0,
                parent: None,
            });
        }
    }
}

#[cfg(test)]
#[path = "disk_map_layout_tests.rs"]
mod tests;
