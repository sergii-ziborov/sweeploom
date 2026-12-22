use std::collections::{HashMap, HashSet};

use sweeploom_core::{ProcessKey, ProcessSnapshot};

/// Find processes whose parent chain contains a cycle in one pass over the snapshot.
pub(crate) fn parent_cycle_members(
    processes: &[ProcessSnapshot],
    by_key: &HashMap<ProcessKey, &ProcessSnapshot>,
) -> HashSet<ProcessKey> {
    let mut finished = HashSet::new();
    let mut cycle_members = HashSet::new();
    for process in processes {
        if finished.contains(&process.key) {
            continue;
        }
        let mut path = Vec::new();
        let mut path_indices = HashMap::new();
        let mut current = Some(process.key);
        while let Some(key) = current {
            if finished.contains(&key) {
                break;
            }
            if let Some(start) = path_indices.get(&key).copied() {
                cycle_members.extend(path[start..].iter().copied());
                break;
            }
            let Some(item) = by_key.get(&key) else {
                break;
            };
            path_indices.insert(key, path.len());
            path.push(key);
            current = item.parent;
        }
        finished.extend(path);
    }
    cycle_members
}
