//! Case-folded keys (B.4.2). `to_lowercase` per component and no Unicode normalization, as NTFS,
//! exFAT and FAT do none. Source, target and manifest are joined on these keys.

use std::collections::HashMap;

use crate::walk::RelPath;

/// Turns relative paths into join keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Keyer {
    /// The target ignores letter case.
    pub ci: bool,
}

impl Keyer {
    /// The key of `rel`: folded on a case-insensitive target, as is otherwise.
    pub(crate) fn key(self, rel: &str) -> String {
        if self.ci {
            rel.to_lowercase()
        } else {
            rel.to_owned()
        }
    }
}

/// Maps target paths to the letter case of the source folders above them, so a path listed on
/// the target before a folder case-rename names the same file after it.
pub(crate) struct DirCase {
    keyer: Keyer,
    exact: HashMap<String, String>,
}

impl DirCase {
    /// Build from the source folders.
    pub(crate) fn new(keyer: Keyer, dirs: &[RelPath]) -> Self {
        let exact = dirs
            .iter()
            .map(|d| (keyer.key(&d.0), d.0.clone()))
            .collect();
        Self { keyer, exact }
    }

    /// `rel` with every folder that also exists in the source spelled as in the source.
    pub(crate) fn rebase(&self, rel: &RelPath) -> RelPath {
        let parts: Vec<&str> = rel.0.split('/').collect();
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(part);
            if i + 1 < parts.len()
                && let Some(src) = self.exact.get(&self.keyer.key(&out))
            {
                out.clone_from(src);
            }
        }
        RelPath(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_fold_only_on_case_insensitive_targets() {
        assert_eq!(Keyer { ci: true }.key("Foo/BÄR.txt"), "foo/bär.txt");
        assert_eq!(Keyer { ci: false }.key("Foo/BÄR.txt"), "Foo/BÄR.txt");
    }

    #[test]
    fn target_paths_take_the_source_folder_case() {
        let keyer = Keyer { ci: true };
        let dirs = [RelPath("Photos".into()), RelPath("Photos/Raw".into())];
        let map = DirCase::new(keyer, &dirs);
        assert_eq!(
            map.rebase(&RelPath("photos/raw/A.CR3".into())).0,
            "Photos/Raw/A.CR3"
        );
        assert_eq!(map.rebase(&RelPath("other/x".into())).0, "other/x");
        assert_eq!(map.rebase(&RelPath("PHOTOS".into())).0, "PHOTOS");
    }
}
