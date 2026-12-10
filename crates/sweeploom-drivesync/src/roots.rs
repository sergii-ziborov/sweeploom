//! Checks on a job and its roots before anything is read or written (B.3, B.4.8 #1, #7, #10).

use std::path::{Component, Path, PathBuf};

use crate::SyncError;
use crate::config::LIMITS;
use crate::config_check::{check_id, check_rel_dir};
use crate::names::META_DIR;
use crate::source::SourceFs;
use crate::types::{Job, Mode, Roots, Source};

fn invalid(text: impl Into<String>) -> SyncError {
    SyncError::InvalidConfig(text.into())
}

/// The job's own settings and the shape of `roots`: the meta folder is `.sweeploom-sync`, the
/// target ends in `<root_dir>\<target>`, and neither holds the other.
pub(crate) fn check_job(job: &Job, roots: &Roots) -> Result<(), SyncError> {
    check_id(&job.id).map_err(invalid)?;
    if job.excludes.len() > LIMITS.excludes {
        return Err(invalid(format!(
            "at most {} exclude patterns",
            LIMITS.excludes
        )));
    }
    let meta_ok = roots
        .meta
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(META_DIR));
    if !meta_ok {
        return Err(invalid("the drive's meta folder must be .sweeploom-sync"));
    }
    match &job.source {
        Source::Vault => {
            if !job.target.is_empty() || job.mode != Mode::Copy {
                return Err(invalid("the vault job has no folder and is never mirrored"));
            }
        }
        Source::Folder(_) => {
            check_rel_dir(&job.target).map_err(invalid)?;
            let parts: Vec<&str> = job.target.split(['\\', '/']).collect();
            let names = normal_names(&roots.target);
            let tail_ok = names.len() > parts.len()
                && names[names.len() - parts.len()..]
                    .iter()
                    .zip(&parts)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b));
            if !tail_ok {
                return Err(invalid(
                    "the drive folder does not match the job's folder name",
                ));
            }
            if roots.target.starts_with(&roots.meta) || roots.meta.starts_with(&roots.target) {
                return Err(invalid("the job folder overlaps .sweeploom-sync"));
            }
        }
    }
    Ok(())
}

fn normal_names(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

/// The canonical source folder of a folder job: it exists, and it neither holds nor sits inside
/// the target, and it is not on the target volume.
pub(crate) fn source_root(
    job: &Job,
    roots: &Roots,
    src: &dyn SourceFs,
) -> Result<PathBuf, SyncError> {
    let Source::Folder(path) = &job.source else {
        return Err(invalid("not a folder job"));
    };
    if !path.is_absolute() {
        return Err(invalid("the source folder must be a full path"));
    }
    match src.stat(path) {
        Ok(m) if m.is_dir => {}
        _ => return Err(SyncError::SourceMissing),
    }
    let source = src.canonical(path);
    for side in [&roots.target, &roots.meta] {
        let side = canonical_existing(side);
        if contains(&source, &side) || contains(&side, &source) {
            return Err(invalid(
                "the source folder and the drive folder must not contain each other",
            ));
        }
    }
    if let Some(volume) = guid_root(&roots.target) {
        let volume = canonical_existing(Path::new(volume));
        if first_component(&volume).is_some()
            && first_component(&volume) == first_component(&source)
        {
            return Err(invalid("the source folder is on the drive itself"));
        }
    }
    Ok(source)
}

/// The canonical form of `path`'s nearest existing ancestor, with the rest appended.
fn canonical_existing(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut cur = path;
    loop {
        if let Ok(c) = std::fs::canonicalize(cur) {
            return rest.iter().rev().fold(c, |acc: PathBuf, n| acc.join(n));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(p), Some(n)) => {
                rest.push(n.to_os_string());
                cur = p;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// `a` is `b` or holds it, component-wise; letter case is ignored on Windows.
pub(crate) fn contains(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| -> Vec<String> {
        p.components()
            .map(|c| {
                let s = c.as_os_str().to_string_lossy().into_owned();
                if cfg!(windows) { s.to_lowercase() } else { s }
            })
            .collect()
    };
    let (a, b) = (norm(a), norm(b));
    a.len() <= b.len() && a.iter().zip(&b).all(|(x, y)| x == y)
}

/// `\\?\Volume{GUID}\` when `path` starts with one.
fn guid_root(path: &Path) -> Option<&str> {
    let s = path.to_str()?;
    let end = s.find("}\\")?;
    s.starts_with(r"\\?\Volume{").then(|| &s[..end + 2])
}

fn first_component(path: &Path) -> Option<String> {
    match path.components().next()? {
        Component::Prefix(p) => Some(p.as_os_str().to_string_lossy().to_lowercase()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containment_is_component_wise() {
        assert!(contains(Path::new("/a/b"), Path::new("/a/b/c")));
        assert!(contains(Path::new("/a/b"), Path::new("/a/b")));
        assert!(!contains(Path::new("/a/b"), Path::new("/a/bc")));
        assert!(!contains(Path::new("/a/b/c"), Path::new("/a/b")));
    }

    #[test]
    fn guid_roots_are_recognised() {
        let p = Path::new(r"\\?\Volume{0a1b2c3d-0000-0000-0000-000000000000}\Sync\Work");
        assert_eq!(
            guid_root(p),
            Some(r"\\?\Volume{0a1b2c3d-0000-0000-0000-000000000000}\")
        );
        assert_eq!(guid_root(Path::new(r"C:\Sync\Work")), None);
    }

    #[test]
    fn missing_ancestors_are_appended_to_the_canonical_base() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("x").join("y");
        let c = canonical_existing(&deep);
        assert!(c.ends_with(Path::new("x").join("y")));
        assert!(contains(&std::fs::canonicalize(dir.path()).unwrap(), &c));
    }
}
