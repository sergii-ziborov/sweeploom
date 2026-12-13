//! `jobs/<id>/manifest.json` and `journal.tsv` on the drive (B.4.1, B.4.3, B.4.4).
//!
//! Entries are keyed by the case-folded path on a case-insensitive target. Saves are atomic
//! (part file, `sync_all`, rename).

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fs::TargetFs;
use crate::walk::RelPath;

/// Who wrote the target file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Origin {
    /// SweepLoom's own copy.
    Sync,
    /// Found on the drive; the user's file as far as SweepLoom knows.
    Unknown,
}

/// Both sides as of the last copy: `[size, mtime_ns]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ManEntry {
    pub src: (u64, i64),
    pub dst: (u64, i64),
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub origin: Origin,
}

/// The manifest of one job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub version: u32,
    pub job: String,
    /// The last run finished and every entry is trustworthy.
    pub complete: bool,
    /// Archive stamp of the last run (`2026-12-10_140212`).
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub files: BTreeMap<String, ManEntry>,
    /// A Mirror run has completed on this manifest (no `FirstMirror` review again).
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirrored: bool,
    /// Rebuilt from a target listing and never completed since.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rebuilt: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(b: &bool) -> bool {
    !*b
}

impl Manifest {
    /// An empty manifest rebuilt from scratch.
    pub(crate) fn fresh(job: &str) -> Self {
        Self {
            version: 1,
            job: job.to_owned(),
            complete: false,
            run: String::new(),
            files: BTreeMap::new(),
            mirrored: false,
            rebuilt: true,
        }
    }

    /// Missing, corrupt or rebuilt: `keep_versions` is forced and Mirror needs a review.
    pub(crate) fn is_fresh(&self) -> bool {
        self.rebuilt
    }
}

/// `meta/jobs/<id>`.
pub(crate) fn job_dir(meta: &Path, job: &str) -> PathBuf {
    meta.join("jobs").join(job)
}

/// A loaded manifest.
pub(crate) struct Loaded {
    pub man: Manifest,
    /// Why it was rebuilt, when it was damaged.
    pub warn: Option<String>,
    /// A journal was merged: save the manifest, then drop the journal.
    pub journal: bool,
}

/// Load the manifest and merge the journal of an interrupted run. Missing or corrupt files give
/// a fresh manifest (`warn` says why when it was corrupt). Other I/O errors are returned.
pub(crate) fn load(fs: &dyn TargetFs, meta: &Path, job: &str) -> io::Result<Loaded> {
    let dir = job_dir(meta, job);
    let (mut man, warn) = match fs.read(&dir.join("manifest.json")) {
        Ok(bytes) => match parse(&bytes, job) {
            Ok(man) => (man, None),
            Err(why) => (Manifest::fresh(job), Some(why)),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Manifest::fresh(job), None),
        Err(e) => return Err(e),
    };
    let journal = match fs.read(&dir.join("journal.tsv")) {
        Ok(bytes) => {
            merge_journal(&mut man, &String::from_utf8_lossy(&bytes));
            true
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    Ok(Loaded { man, warn, journal })
}

fn parse(bytes: &[u8], job: &str) -> Result<Manifest, String> {
    let man: Manifest = serde_json::from_slice(bytes).map_err(|e| {
        format!(
            "The sync manifest was damaged (line {}, column {}); it was rebuilt",
            e.line(),
            e.column()
        )
    })?;
    if man.version != 1 || man.job != job {
        return Err("The sync manifest belongs to another version or job; it was rebuilt".into());
    }
    if man.files.keys().any(|k| !RelPath(k.clone()).is_safe()) {
        return Err("The sync manifest named a path outside the job folder; it was rebuilt".into());
    }
    Ok(man)
}

/// Write the manifest atomically.
pub(crate) fn save(fs: &dyn TargetFs, meta: &Path, man: &Manifest) -> io::Result<()> {
    let dir = job_dir(meta, &man.job);
    fs.create_dir_all(&dir)?;
    let part = dir.join(".manifest.json.sweeploom-part");
    let text = serde_json::to_vec(man).map_err(io::Error::other)?;
    let mut w = fs.create_part(&part)?;
    w.write_all(&text)?;
    w.sync_all()?;
    drop(w);
    fs.rename(&part, &dir.join("manifest.json"))
}

/// Remove the journal after its lines are in a saved manifest.
pub(crate) fn drop_journal(fs: &dyn TargetFs, meta: &Path, job: &str) -> io::Result<()> {
    match fs.remove_file(&job_dir(meta, job).join("journal.tsv")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Open the journal for appending.
pub(crate) fn open_journal(
    fs: &dyn TargetFs,
    meta: &Path,
    job: &str,
) -> io::Result<Box<dyn crate::fs::WriteSync>> {
    let dir = job_dir(meta, job);
    fs.create_dir_all(&dir)?;
    fs.open_append(&dir.join("journal.tsv"))
}

/// One journal line: `key \t src size \t src mtime \t dst size \t dst mtime`, or `None` for a key
/// a line cannot hold.
pub(crate) fn journal_line(key: &str, e: &ManEntry) -> Option<String> {
    if key.contains(['\t', '\n', '\r']) {
        return None;
    }
    Some(format!(
        "{key}\t{}\t{}\t{}\t{}\n",
        e.src.0, e.src.1, e.dst.0, e.dst.1
    ))
}

/// Fold journal lines into the manifest (later lines win). Torn or unsafe lines are ignored:
/// only lines that end in a newline count, since a yank mid-append can leave a last line
/// whose fields all parse but whose final number was cut short.
pub(crate) fn merge_journal(man: &mut Manifest, text: &str) {
    let whole = text.rfind('\n').map_or("", |end| &text[..end]);
    for line in whole.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 5 || !RelPath(f[0].to_owned()).is_safe() {
            continue;
        }
        let (Ok(ss), Ok(sm), Ok(ds), Ok(dm)) =
            (f[1].parse(), f[2].parse(), f[3].parse(), f[4].parse())
        else {
            continue;
        };
        let entry = ManEntry {
            src: (ss, sm),
            dst: (ds, dm),
            sha256: None,
            origin: Origin::Sync,
        };
        man.files.insert(f[0].to_owned(), entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::StdFs;

    fn entry(n: u64) -> ManEntry {
        ManEntry {
            src: (n, 10),
            dst: (n, 20),
            sha256: None,
            origin: Origin::Sync,
        }
    }

    #[test]
    fn save_load_and_journal_merge() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().join(".sweeploom-sync");
        let mut man = Manifest::fresh("j-1");
        man.files.insert("a.txt".into(), entry(1));
        save(&StdFs, &meta, &man).unwrap();
        let mut j = open_journal(&StdFs, &meta, "j-1").unwrap();
        j.write_all(journal_line("b/c.txt", &entry(2)).unwrap().as_bytes())
            .unwrap();
        j.write_all(b"../evil\t1\t1\t1\t1\n").unwrap();
        // Every field parses, but the last number was cut short by a yank: no newline, no entry.
        j.write_all(b"torn\t1\t10\t1\t2").unwrap();
        drop(j);
        let back = load(&StdFs, &meta, "j-1").unwrap();
        assert!(back.warn.is_none() && back.journal);
        assert_eq!(back.man.files.len(), 2);
        assert_eq!(back.man.files["b/c.txt"], entry(2));
        drop_journal(&StdFs, &meta, "j-1").unwrap();
        drop_journal(&StdFs, &meta, "j-1").unwrap();
        assert!(journal_line("a\tb", &entry(1)).is_none());
    }

    #[test]
    fn a_planted_dot_dot_or_damage_rebuilds_the_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().to_path_buf();
        let jd = job_dir(&meta, "j-1");
        std::fs::create_dir_all(&jd).unwrap();
        let evil = r#"{"version":1,"job":"j-1","complete":true,"files":{"../../x":{"src":[1,1],"dst":[1,1],"origin":"sync"}}}"#;
        std::fs::write(jd.join("manifest.json"), evil).unwrap();
        let l = load(&StdFs, &meta, "j-1").unwrap();
        assert!(l.man.is_fresh() && l.man.files.is_empty());
        assert!(l.warn.unwrap().contains("outside the job folder"));
        std::fs::write(jd.join("manifest.json"), "{ not json").unwrap();
        let l = load(&StdFs, &meta, "j-1").unwrap();
        assert!(l.man.is_fresh() && l.warn.unwrap().contains("line 1"));
        let l = load(&StdFs, &meta, "j-2").unwrap();
        assert!(l.man.is_fresh() && l.warn.is_none() && !l.journal);
    }
}
