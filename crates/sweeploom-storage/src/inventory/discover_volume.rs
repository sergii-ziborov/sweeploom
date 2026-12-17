//! Discovery from a volume root: `C:\Users` is not one tree with one project budget.

use std::path::{Path, PathBuf};

use super::discover_scan::scan_dir;
use super::roots_system::is_profiles_dir;

/// Replace the profiles folder of a volume root (`Users`, `home`) by the folders of every
/// profile (`Users\me\Documents`, `Users\me\source`, ...), so each is a tree of its own.
/// Every other child stays as it is. Hidden and tool folders (`AppData`, `.cargo`) were
/// already left out by the listing.
///
/// A marker directly in `Users` or in a profile folder is not a project (a dotfiles repository
/// in `~` would swallow everything), so those two levels are never recorded.
pub(super) fn expand_volume_children(children: Vec<PathBuf>) -> Vec<PathBuf> {
    children
        .into_iter()
        .flat_map(|child| {
            if is_profiles(&child) {
                profile_folders(&child)
            } else {
                vec![child]
            }
        })
        .collect()
}

fn is_profiles(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_profiles_dir)
}

fn profile_folders(profiles: &Path) -> Vec<PathBuf> {
    let Some(scan) = scan_dir(profiles) else {
        return Vec::new();
    };
    scan.children
        .iter()
        .filter_map(|profile| scan_dir(profile))
        .flat_map(|profile| profile.children)
        .collect()
}
