//! Path comparison: component-wise, case-insensitive on Windows.

use std::path::{Component, Path, PathBuf};

/// The comparable components of a path (lowercase on Windows; `.` dropped).
pub(crate) fn comps(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let text = c.as_os_str().to_string_lossy();
            if cfg!(windows) {
                text.to_lowercase()
            } else {
                text.into_owned()
            }
        })
        .collect()
}

/// One string per path for hash lookups; equal exactly when [`same_path`] holds.
pub(crate) fn key(path: &Path) -> String {
    comps(path).join("\u{1f}")
}

/// The same path (case-insensitive on Windows, trailing separators ignored).
#[must_use]
pub fn same_path(a: &Path, b: &Path) -> bool {
    comps(a) == comps(b)
}

/// `path` is `root` or lies below it.
#[must_use]
pub fn is_under(path: &Path, root: &Path) -> bool {
    let path = comps(path);
    let root = comps(root);
    path.len() >= root.len() && path[..root.len()] == root[..]
}

/// `path` relative to `root`, when it is under it (empty for the root itself). The returned
/// components keep their original case.
#[must_use]
pub fn rel_path(path: &Path, root: &Path) -> Option<PathBuf> {
    if !is_under(path, root) {
        return None;
    }
    let skip = comps(root).len();
    Some(
        path.components()
            .filter(|c| !matches!(c, Component::CurDir))
            .skip(skip)
            .collect(),
    )
}

/// Number of components below `root` (0 for the root itself).
pub(crate) fn depth_below(path: &Path, root: &Path) -> usize {
    comps(path).len().saturating_sub(comps(root).len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_and_relative_paths() {
        let root = Path::new("/media/u/stick");
        let proj = Path::new("/media/u/stick/work/app");
        assert!(is_under(proj, root));
        assert!(is_under(root, root));
        assert!(!is_under(Path::new("/media/u/sticky/app"), root));
        assert_eq!(rel_path(proj, root), Some(PathBuf::from("work/app")));
        assert_eq!(rel_path(root, root), Some(PathBuf::new()));
        assert_eq!(rel_path(Path::new("/other"), root), None);
        assert_eq!(depth_below(proj, root), 2);
        assert!(same_path(Path::new("/a/b/"), Path::new("/a/./b")));
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_compare_without_case() {
        assert!(same_path(
            Path::new(r"C:\Repo\App"),
            Path::new(r"c:\repo\app")
        ));
        assert!(is_under(Path::new(r"E:\Work\X"), Path::new(r"e:\")));
        assert_eq!(key(Path::new(r"C:\A")), key(Path::new(r"c:\a")));
    }
}
