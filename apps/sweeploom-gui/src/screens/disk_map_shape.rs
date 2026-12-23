//! Small pure helpers of the sunburst: ring radii, labels, hit tests and chain merging.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path, PathBuf};

use sweeploom_storage::DirectoryNode;

use super::{Arc, Layout};

/// Inner and outer radius of every ring. The hole is 0.30 R; rings share their edges.
pub(crate) fn radii(radius: f32, rings: usize) -> Vec<(f32, f32)> {
    let hole = radius * 0.30;
    let width = (radius - hole) / rings.max(1) as f32;
    let edge = |index: usize| {
        if index >= rings {
            radius
        } else {
            hole + width * index as f32
        }
    };
    (0..rings)
        .map(|ring| (edge(ring), edge(ring + 1)))
        .collect()
}

/// `C:\` for a drive root, the folder name otherwise, `/` for a Unix root.
pub(crate) fn root_label(path: &Path) -> String {
    let text = crate::format::short_path(path);
    let trimmed = text.trim_end_matches(['/', '\\']);
    let drive = trimmed.len() == 2 && trimmed.ends_with(':');
    if drive {
        return format!("{trimmed}\\");
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .map_or_else(|| "/".to_owned(), str::to_owned)
}

/// The node at `path` below `node`, `node` included.
pub(crate) fn find<'a>(node: &'a DirectoryNode, path: &Path) -> Option<&'a DirectoryNode> {
    if node.path == path {
        return Some(node);
    }
    if !path.starts_with(&node.path) {
        return None;
    }
    node.children.iter().find_map(|child| find(child, path))
}

/// The arc of `ring` that holds `angle`, as the painter lays angles out from -90 degrees.
pub(crate) fn hit(layout: &Layout, angle: f32, ring: usize) -> Option<usize> {
    let mut at = angle;
    while at < -FRAC_PI_2 {
        at += TAU;
    }
    while at >= -FRAC_PI_2 + TAU {
        at -= TAU;
    }
    layout
        .arcs
        .iter()
        .position(|arc| arc.ring == ring && at >= arc.start && at < arc.end)
        .or_else(|| {
            // The very end of the circle belongs to the last arc of the ring.
            layout
                .arcs
                .iter()
                .enumerate()
                .filter(|(_, arc)| arc.ring == ring && at <= arc.end)
                .max_by(|left, right| left.1.end.total_cmp(&right.1.end))
                .map(|(index, _)| index)
        })
}

/// Follow the single dominant child while everything else stays under `min_sweep`.
/// Returns the deepest node reached and the ` › name` labels of the steps.
pub(crate) fn compact(
    node: &DirectoryNode,
    sweep: f32,
    min_sweep: f32,
) -> (&DirectoryNode, String) {
    let mut node = node;
    let mut label = String::new();
    for _ in 0..64 {
        let total = family_bytes(node);
        let Some(big) = node.children.iter().max_by_key(|child| child.disk_bytes()) else {
            break;
        };
        let share = |bytes: u64| sweep * bytes as f32 / total.max(1) as f32;
        let rest = total.saturating_sub(big.disk_bytes());
        if total == 0
            || big.is_file
            || share(big.disk_bytes()) < min_sweep
            || share(rest) >= min_sweep
        {
            break;
        }
        label.push_str(" › ");
        label.push_str(&name_of(&big.path));
        node = big;
    }
    (node, label)
}

pub(super) fn family_bytes(node: &DirectoryNode) -> u64 {
    let children = node
        .children
        .iter()
        .map(DirectoryNode::disk_bytes)
        .fold(0_u64, u64::saturating_add);
    node.disk_bytes().max(children)
}

pub(super) fn name_of(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| root_label(path), str::to_owned)
}

/// The one line under the map for `arc`: name, size, share of `base` and file count.
pub(crate) fn caption(arc: &Arc, base: u64, base_label: &str) -> String {
    let mut parts = vec![arc.label.clone(), crate::format::format_bytes(arc.bytes)];
    if base > 0 {
        let percent = arc.bytes as f64 / base as f64 * 100.0;
        parts.push(format!("{percent:.1}% of {base_label}"));
    }
    if arc.files > 0 {
        parts.push(format!("{} files", crate::format::thousands(arc.files)));
    }
    parts.join(" · ")
}

/// Segments from the scan root to `zoom`, each with the folder a click opens.
/// A chain that the map draws as one arc is one segment. The first segment opens the root.
///
/// `mixed`: the root view shares its first ring with Free space, so the map does not merge the
/// root's own chain into its centre, and neither does the first segment.
pub(crate) fn breadcrumbs(
    root: &DirectoryNode,
    zoom: Option<&Path>,
    min_sweep: f32,
    mixed: bool,
) -> Vec<(String, Option<PathBuf>)> {
    let (mut deep, chain) = if mixed {
        (root, String::new())
    } else {
        compact(root, TAU, min_sweep)
    };
    let mut out = vec![(format!("{}{chain}", root_label(&root.path)), None)];
    let Some(zoom) = zoom else {
        return out;
    };
    while deep.path != zoom {
        let Some(next) = deep
            .children
            .iter()
            .find(|child| zoom.starts_with(&child.path))
        else {
            break;
        };
        let (end, chain) = compact(next, TAU, min_sweep);
        out.push((
            format!("{}{chain}", name_of(&next.path)),
            Some(end.path.clone()),
        ));
        deep = end;
    }
    out
}
