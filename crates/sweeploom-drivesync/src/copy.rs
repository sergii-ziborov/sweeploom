//! One file, written yank-safe (B.4.5): part file, `sync_all`, mtime, then one placing step.
//! Plus the other per-file target operations: case renames, "(drive copy …)" renames, and
//! Mirror deletes into the archive.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use sha2::{Digest, Sha256};

use crate::archive;
use crate::clock::{same_mtime, to_ns};
use crate::hash;
use crate::manifest::{ManEntry, Origin};
use crate::names::{case_name, drive_copy_name, part_name};
use crate::run_state::{Cx, Fail, St};
use crate::walk::RelPath;

const BUF: usize = 1 << 20;

/// How the new file takes its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// No file is there (if one appeared since the plan, it is archived first).
    New,
    /// Replace the file there; `archive` moves the old one into the archive in the same step.
    Replace { archive: bool },
}

/// How a copy ended when it did not fail.
pub(crate) enum Copied {
    /// Copied this many bytes.
    Done(u64),
    /// The source kept changing while being copied (`Skip { SourceChanging }`).
    Changing,
}

/// Copy `rel` from the source to the target.
pub(crate) fn file(cx: &Cx<'_>, st: &mut St, rel: &RelPath, place: Place) -> Result<Copied, Fail> {
    let fail = |st: &St, e: io::Error| cx.fail(st, &e);
    let src_path = rel.under(&cx.source).map_err(|e| fail(st, e))?;
    let final_ = rel.under(&cx.roots.target).map_err(|e| fail(st, e))?;
    let part = final_.with_file_name(part_name(rel.file_name()));
    let written = write_checked(cx, &src_path, &part);
    let (src_meta, sha) = match written {
        Ok(Some(done)) => done,
        Ok(None) => return Ok(Copied::Changing),
        Err(e) => {
            let _ = cx.fs.remove_file(&part);
            return Err(fail(st, e));
        }
    };
    let placed = finish(cx, st, rel, &part, &final_, place, src_meta.mtime, &sha);
    let dst = match placed {
        Ok(dst) => dst,
        Err(e) => {
            let _ = cx.fs.remove_file(&part);
            return Err(fail(st, e));
        }
    };
    let entry = ManEntry {
        src: (src_meta.size, to_ns(src_meta.mtime)),
        dst: (dst.size, to_ns(dst.mtime)),
        sha256: cx.job.verify.then_some(sha),
        origin: Origin::Sync,
    };
    st.placed(cx, rel, entry, src_meta.size)?;
    Ok(Copied::Done(src_meta.size))
}

/// Write the part file, retrying once when the source changes meanwhile. `None` when it is
/// still changing (the part file is removed).
fn write_checked(
    cx: &Cx<'_>,
    src: &Path,
    part: &Path,
) -> io::Result<Option<(crate::fs::Meta, String)>> {
    for _ in 0..2 {
        let before = cx.src.stat(src)?;
        let (bytes, sha) = write_part(cx, src, part)?;
        let after = cx.src.stat(src)?;
        if after == before && bytes == before.size {
            return Ok(Some((before, sha)));
        }
        cx.fs.remove_file(part)?;
    }
    Ok(None)
}

/// Steps 1-2: the part file with a 1 MiB buffer, hashed while copying, then `sync_all`.
fn write_part(cx: &Cx<'_>, src: &Path, part: &Path) -> io::Result<(u64, String)> {
    let mut input = cx.src.open(src)?;
    let mut out = cx.fs.create_part(part)?;
    let mut buf = vec![0u8; BUF];
    let mut h = Sha256::new();
    let mut total = 0u64;
    loop {
        if cx.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        total += n as u64;
    }
    out.flush()?;
    out.sync_all()?;
    Ok((total, hash::hex(&h.finalize())))
}

/// Steps 3-4: mtime, optional read-back, then the placing step. Returns the final metadata.
#[allow(clippy::too_many_arguments)]
fn finish(
    cx: &Cx<'_>,
    st: &mut St,
    rel: &RelPath,
    part: &Path,
    final_: &Path,
    place: Place,
    mtime: std::time::SystemTime,
    sha: &str,
) -> io::Result<crate::fs::Meta> {
    cx.fs.set_mtime(part, mtime)?;
    if cx.job.verify {
        let back = hash::of_reader(cx.fs.open_read(part)?)?;
        if back != sha {
            return Err(io::Error::other(
                "the copy on the drive differs from the source",
            ));
        }
    }
    let exists = cx.fs.metadata(final_).is_ok();
    let archive = match place {
        Place::New => exists,
        Place::Replace { archive } => archive || !may_overwrite(cx, st, rel)?,
    };
    if exists && archive {
        let backup = archive_path(cx, rel)?;
        cx.fs.replace_with_backup(final_, part, &backup)?;
        st.archived += 1;
    } else {
        cx.fs.rename(part, final_)?;
    }
    cx.fs.metadata(final_)
}

/// B.4.8 #2 with `keep_versions` off: overwrite only SweepLoom's own unchanged copy.
fn may_overwrite(cx: &Cx<'_>, st: &St, rel: &RelPath) -> io::Result<bool> {
    let Some(entry) = st.man.files.get(&cx.keyer.key(&rel.0)) else {
        return Ok(false);
    };
    let now = cx.fs.metadata(&rel.under(&cx.roots.target)?)?;
    Ok(entry.origin == Origin::Sync
        && now.size == entry.dst.0
        && same_mtime(now.mtime, crate::clock::from_ns(entry.dst.1), cx.roots.fs))
}

/// A free archive path for `rel` in this run, with its folder created.
fn archive_path(cx: &Cx<'_>, rel: &RelPath) -> io::Result<PathBuf> {
    let stamp = cx.stamp.archive();
    let path = archive::free_path_for(
        cx.fs,
        &cx.roots.meta,
        &stamp,
        &archive::job_key(cx.job),
        rel,
    )?;
    if let Some(dir) = path.parent() {
        cx.fs.create_dir_all(dir)?;
    }
    Ok(path)
}

/// `from` → `.to.sweeploom-case` → `to` (B.4.2).
pub(crate) fn case_rename(cx: &Cx<'_>, from: &RelPath, to: &RelPath) -> io::Result<()> {
    let from_p = from.under(&cx.roots.target)?;
    let to_p = to.under(&cx.roots.target)?;
    let tmp = from_p.with_file_name(case_name(to.file_name()));
    cx.fs.rename(&from_p, &tmp)?;
    cx.fs.rename(&tmp, &to_p)
}

/// `KeepBoth`: rename the target file to "name (drive copy …).ext" next to it.
pub(crate) fn keep_aside(cx: &Cx<'_>, rel: &RelPath) -> io::Result<()> {
    let path = rel.under(&cx.roots.target)?;
    let stamp = cx.stamp.minute();
    for n in 1..1000 {
        let aside = path.with_file_name(drive_copy_name(rel.file_name(), &stamp, n));
        if cx.fs.metadata(&aside).is_err() {
            return cx.fs.rename(&path, &aside);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free \"drive copy\" name",
    ))
}

/// Mirror: move `rel` into the archive (never an unlink). Leaves it when the source has it again.
pub(crate) fn delete(cx: &Cx<'_>, st: &mut St, rel: &RelPath) -> io::Result<bool> {
    if cx.src.stat(&rel.under(&cx.source)?).is_ok() {
        return Ok(false);
    }
    let path = rel.under(&cx.roots.target)?;
    let backup = archive_path(cx, rel)?;
    cx.fs.rename(&path, &backup)?;
    st.archived += 1;
    st.man.files.remove(&cx.keyer.key(&rel.0));
    Ok(true)
}
