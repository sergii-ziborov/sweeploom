//! One path shape for comparisons and display on every platform.

use std::path::{Path, PathBuf};

/// `fs::canonicalize` without the Windows verbatim prefix (`\\?\C:\x` becomes
/// `C:\x`, `\\?\UNC\host\share` becomes `\\host\share`), so canonical paths
/// compare equal to paths built from `read_dir` and the environment. Falls
/// back to the input when the path cannot be resolved.
#[must_use]
pub fn canonical_path(path: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    map_firmlink(&strip_verbatim(&resolved))
}

/// macOS shows its data volume twice: /System/Volumes/Data/Users/x is /Users/x. Map the first
/// form to the second so a project is never seen under two paths. Any other path is unchanged.
#[must_use]
pub fn map_firmlink(path: &Path) -> PathBuf {
    match path.strip_prefix("/System/Volumes/Data") {
        Ok(rest) => Path::new("/").join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// Last path component, accepting either separator even in a report from another OS.
#[must_use]
pub fn path_file_name(path: &Path) -> String {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() || (trimmed.len() == 2 && trimmed.ends_with(':')) {
        return String::new();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_owned()
}

fn folded(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    };
    let windows = cfg!(windows) || text.starts_with(r"\\") || text.as_bytes().get(1) == Some(&b':');
    let text = if windows {
        text.replace('\\', "/").to_lowercase()
    } else {
        text
    };
    let trimmed = text.trim_end_matches('/');
    if trimmed.is_empty() && text.starts_with('/') {
        "/".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Equal paths, ignoring separator style and Windows case on every host OS.
#[must_use]
pub fn same_path(a: &Path, b: &Path) -> bool {
    folded(a) == folded(b)
}

/// `path` is `root` or below it, with the same rules as [`same_path`].
#[must_use]
pub fn path_is_under(path: &Path, root: &Path) -> bool {
    let (path, root) = (folded(path), folded(root));
    path == root
        || path
            .strip_prefix(&root)
            .is_some_and(|rest| root.ends_with('/') || rest.starts_with('/'))
}

/// Remove the Windows verbatim prefix; other platforms return the path as is.
#[must_use]
pub fn strip_verbatim(path: &Path) -> PathBuf {
    if cfg!(windows) {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_prefixes_are_removed_on_windows_only() {
        let drive = strip_verbatim(Path::new(r"\\?\C:\Users\me"));
        let unc = strip_verbatim(Path::new(r"\\?\UNC\host\share\x"));
        if cfg!(windows) {
            assert_eq!(drive, PathBuf::from(r"C:\Users\me"));
            assert_eq!(unc, PathBuf::from(r"\\host\share\x"));
        } else {
            assert_eq!(drive, PathBuf::from(r"\\?\C:\Users\me"));
        }
        assert_eq!(strip_verbatim(Path::new("/tmp/x")), PathBuf::from("/tmp/x"));
    }

    #[test]
    fn the_macos_data_volume_maps_to_the_root() {
        let data = Path::new("/System/Volumes/Data");
        assert_eq!(map_firmlink(data), Path::new("/"));
        assert_eq!(
            map_firmlink(&data.join("Users").join("me")),
            Path::new("/Users/me")
        );
        for same in [
            "/Users/me",
            "/System/Volumes/Preboot",
            "/System/Volumes/DataX/a",
            "/x",
        ] {
            assert_eq!(map_firmlink(Path::new(same)), Path::new(same), "{same}");
        }
    }

    #[test]
    fn report_paths_accept_either_separator_on_every_host() {
        let root = Path::new(r"C:\Users\Me");
        let child = Path::new(r"C:\Users\Me\Documents");
        assert!(path_is_under(child, root));
        assert!(path_is_under(root, root));
        assert!(!path_is_under(Path::new(r"C:\Users\Melon"), root));
        assert!(same_path(root, Path::new("c:/users/me/")));
        assert_eq!(path_file_name(child), "Documents");
        assert_eq!(path_file_name(Path::new("/tmp/report")), "report");
        assert_eq!(path_file_name(Path::new(r"C:\")), "");
        assert_eq!(path_file_name(Path::new("/")), "");
        assert!(path_is_under(Path::new("/tmp/report"), Path::new("/")));
    }
}
