//! The dated archive of replaced and deleted files: `archive/<stamp>/<job name>/<rel>` (B.2,
//! B.4.8 #2 and #11).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::clock::{Stamp, to_secs};
use crate::fs::TargetFs;
use crate::names::sanitize;
use crate::walk::RelPath;

/// `meta/archive`.
pub(crate) fn root(meta: &Path) -> PathBuf {
    meta.join("archive")
}

/// The archive folder of a job inside a run: its name for people, its id so two jobs with
/// the same name never share one key space when the archive is pruned (B.4.8 #11).
pub(crate) fn job_key(job: &crate::types::Job) -> String {
    if job.id.is_empty() {
        job.name.clone()
    } else {
        format!("{} ~{}", job.name, job.id)
    }
}

/// Where the old copy of `rel` goes in run `stamp` of job `job_name` (see [`job_key`]).
pub(crate) fn path_for(
    meta: &Path,
    stamp: &str,
    job_name: &str,
    rel: &RelPath,
) -> io::Result<PathBuf> {
    rel.under(&root(meta).join(stamp).join(sanitize(job_name)))
}

/// A free archive path for `rel`: `path_for`, or with ` (2)`, ` (3)` … when one is taken.
pub(crate) fn free_path_for(
    fs: &dyn TargetFs,
    meta: &Path,
    stamp: &str,
    job_name: &str,
    rel: &RelPath,
) -> io::Result<PathBuf> {
    let first = path_for(meta, stamp, job_name, rel)?;
    if fs.metadata(&first).is_err() {
        return Ok(first);
    }
    for n in 2..1000 {
        let candidate = first.with_file_name(format!("{} ({n})", rel.file_name()));
        if fs.metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "archive name taken",
    ))
}

/// `name` without the ` (2)`, ` (3)` … that [`free_path_for`] adds.
pub(crate) fn unnumbered(name: &str) -> &str {
    let Some(open) = name.strip_suffix(')').and_then(|rest| rest.rfind(" (")) else {
        return name;
    };
    let digits = &name[open + 2..name.len() - 1];
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        &name[..open]
    } else {
        name
    }
}

/// Remove archive folders older than `keep_days`, always keeping the newest `keep_runs` runs and
/// the newest archived version of every path. Returns how many run folders were removed.
///
/// A run folder that still holds the newest version of some path loses its other files and
/// stays. Folders whose name is not an archive stamp are never touched.
pub fn prune_archive(
    meta: &Path,
    fs: &dyn TargetFs,
    keep_days: u32,
    keep_runs: usize,
    now: SystemTime,
) -> io::Result<usize> {
    let base = root(meta);
    let mut runs: Vec<(i64, String)> = match fs.read_dir(&base) {
        Ok(list) => list
            .into_iter()
            .filter(|e| e.meta.is_dir)
            .filter_map(|e| Stamp::parse_archive(&e.name).map(|s| (s.secs(), e.name)))
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    runs.sort_by(|a, b| b.cmp(a));
    let cutoff = to_secs(now) - i64::from(keep_days) * 86_400;
    let mut seen: HashSet<String> = HashSet::new();
    let mut removed = 0;
    for (i, (secs, name)) in runs.iter().enumerate() {
        let dir = base.join(name);
        let prune = i >= keep_runs && *secs < cutoff;
        let mut left = 0;
        for (rel, path) in files_under(fs, &dir)? {
            let newest = seen.insert(rel.to_lowercase());
            if prune && !newest {
                fs.remove_file(&path)?;
            } else {
                left += 1;
            }
        }
        if prune {
            remove_empty_dirs(fs, &dir)?;
            if left == 0 {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

/// Every file under `dir` as (`job/rel` key, path).
fn files_under(fs: &dyn TargetFs, dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((path, rel)) = stack.pop() {
        for e in fs.read_dir(&path)? {
            let child = if rel.is_empty() {
                e.name.clone()
            } else {
                format!("{rel}/{}", e.name)
            };
            if e.meta.is_dir {
                stack.push((path.join(&e.name), child));
            } else {
                out.push((child, path.join(&e.name)));
            }
        }
    }
    Ok(out)
}

/// Remove `dir` and every empty folder below it, bottom-up. Folders with files stay.
fn remove_empty_dirs(fs: &dyn TargetFs, dir: &Path) -> io::Result<bool> {
    let mut empty = true;
    for e in fs.read_dir(dir)? {
        if e.meta.is_dir {
            empty &= remove_empty_dirs(fs, &dir.join(&e.name))?;
        } else {
            empty = false;
        }
    }
    if empty {
        fs.remove_dir(dir)?;
    }
    Ok(empty)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::clock::days_from_civil;
    use crate::fs::StdFs;

    fn at(day: u32) -> SystemTime {
        let secs = days_from_civil(2026, 1, day) * 86_400 + 12 * 3600;
        SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(secs).unwrap())
    }

    fn put(meta: &Path, day: u32, rel: &str) {
        let stamp = Stamp::of(at(day)).archive();
        let path = path_for(meta, &stamp, "Work", &RelPath(rel.into())).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("day {day}")).unwrap();
    }

    fn run_dir(meta: &Path, day: u32) -> PathBuf {
        root(meta).join(Stamp::of(at(day)).archive()).join("Work")
    }

    #[test]
    fn pruning_keeps_the_newest_runs_and_the_newest_version_of_each_path() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().to_path_buf();
        put(&meta, 1, "only-old.txt");
        put(&meta, 1, "a.txt");
        put(&meta, 2, "a.txt");
        put(&meta, 2, "sub/b.txt");
        put(&meta, 3, "sub/b.txt");
        for day in 20..=24 {
            put(&meta, day, "a.txt");
        }
        std::fs::create_dir_all(root(&meta).join("not-a-stamp")).unwrap();
        let removed = prune_archive(&meta, &StdFs, 10, 5, at(31)).unwrap();
        assert_eq!(removed, 1, "only day 2 goes away completely");
        assert_eq!(StdFs.read_dir(&root(&meta)).unwrap().len(), 8);
        assert!(run_dir(&meta, 1).join("only-old.txt").is_file());
        assert!(!run_dir(&meta, 1).join("a.txt").exists());
        assert!(run_dir(&meta, 3).join("sub").join("b.txt").is_file());
        assert!(!root(&meta).join(Stamp::of(at(2)).archive()).exists());
        assert!(
            run_dir(&meta, 20).join("a.txt").is_file(),
            "the newest 5 runs stay"
        );
        assert!(root(&meta).join("not-a-stamp").is_dir());
        assert_eq!(prune_archive(&meta, &StdFs, 10, 5, at(31)).unwrap(), 0);
        let none = dir.path().join("none");
        assert_eq!(prune_archive(&none, &StdFs, 1, 0, at(31)).unwrap(), 0);
    }

    #[test]
    fn a_taken_archive_name_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let rel = RelPath("x/a.txt".into());
        let first = free_path_for(&StdFs, dir.path(), "s", "Work", &rel).unwrap();
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::write(&first, b"1").unwrap();
        let second = free_path_for(&StdFs, dir.path(), "s", "Work", &rel).unwrap();
        assert_eq!(second.file_name().unwrap(), "a.txt (2)");
        assert_eq!(unnumbered("a.txt (2)"), "a.txt");
        assert_eq!(unnumbered("vault.slv.json (12)"), "vault.slv.json");
        for same in ["a.txt", "a (x)", "a ()", "(2)", "a(2)"] {
            assert_eq!(unnumbered(same), same);
        }
    }
}
