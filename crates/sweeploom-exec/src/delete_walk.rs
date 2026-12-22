//! Sequential and bounded-parallel post-order filesystem walks.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::{DeleteFailure, DeleteProgress, DeleteResult, FAST_WORKERS, is_lock_error, reparse};

pub(super) fn standard(
    root: &Path,
    cancel: &AtomicBool,
    result: &mut DeleteResult,
    progress: &mut (dyn FnMut(DeleteProgress) + Send),
) {
    if cancel.load(Ordering::Relaxed) {
        result.cancelled = true;
        return;
    }
    let meta = match std::fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(error) => {
            fail(result, root, error);
            return;
        }
    };
    if meta.is_dir() && !reparse(&meta) {
        match std::fs::read_dir(root) {
            Ok(entries) => {
                for entry in entries {
                    if cancel.load(Ordering::Relaxed) {
                        result.cancelled = true;
                        return;
                    }
                    match entry {
                        Ok(entry) => standard(&entry.path(), cancel, result, progress),
                        Err(error) => fail(result, root, error),
                    }
                }
            }
            Err(error) => fail(result, root, error),
        }
    }
    if cancel.load(Ordering::Relaxed) {
        result.cancelled = true;
        return;
    }
    remove_one(root, meta.is_dir(), result);
    if result
        .failures
        .last()
        .is_some_and(|failure| failure.path == root)
    {
        return;
    }
    result.deleted_entries += 1;
    progress(DeleteProgress {
        deleted: result.deleted_entries,
        current: Some(root.to_path_buf()),
    });
}

fn remove_one(path: &Path, directory: bool, result: &mut DeleteResult) {
    let outcome = if directory {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    };
    if let Err(error) = outcome {
        fail(result, path, error);
    }
}

fn fail(result: &mut DeleteResult, path: &Path, error: std::io::Error) {
    result.failures.push(DeleteFailure {
        path: path.to_path_buf(),
        locked: is_lock_error(&error),
        message: error.to_string(),
    });
}

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    directory: bool,
    depth: usize,
}

pub(super) fn fast(
    root: &Path,
    cancel: &AtomicBool,
    result: &mut DeleteResult,
    progress: &mut (dyn FnMut(DeleteProgress) + Send),
) {
    let mut entries = Vec::new();
    collect(root, 0, cancel, result, &mut entries);
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.depth));
    let mut at = 0;
    while at < entries.len() && !cancel.load(Ordering::Relaxed) {
        let depth = entries[at].depth;
        let mut end = at + 1;
        while end < entries.len() && entries[end].depth == depth {
            end += 1;
        }
        parallel_depth(&entries[at..end], cancel, result, progress);
        at = end;
    }
    if cancel.load(Ordering::Relaxed) {
        result.cancelled = true;
    }
}

fn collect(
    path: &Path,
    depth: usize,
    cancel: &AtomicBool,
    result: &mut DeleteResult,
    out: &mut Vec<Entry>,
) {
    if cancel.load(Ordering::Relaxed) {
        result.cancelled = true;
        return;
    }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) => {
            fail(result, path, error);
            return;
        }
    };
    let directory = meta.is_dir();
    out.push(Entry {
        path: path.to_path_buf(),
        directory,
        depth,
    });
    if !directory || reparse(&meta) {
        return;
    }
    match std::fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => collect(&entry.path(), depth + 1, cancel, result, out),
                    Err(error) => fail(result, path, error),
                }
            }
        }
        Err(error) => fail(result, path, error),
    }
}

fn parallel_depth(
    entries: &[Entry],
    cancel: &AtomicBool,
    result: &mut DeleteResult,
    progress: &mut (dyn FnMut(DeleteProgress) + Send),
) {
    let next = AtomicUsize::new(0);
    let deleted = AtomicU64::new(result.deleted_entries);
    let failures = Mutex::new(Vec::new());
    let progress = Mutex::new(progress);
    std::thread::scope(|scope| {
        for _ in 0..FAST_WORKERS.min(entries.len()) {
            scope.spawn(|| {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(entry) = entries.get(index) else {
                        break;
                    };
                    let mut one = DeleteResult::default();
                    remove_one(&entry.path, entry.directory, &mut one);
                    if one.failures.is_empty() {
                        let count = deleted.fetch_add(1, Ordering::Relaxed) + 1;
                        progress.lock().unwrap()(DeleteProgress {
                            deleted: count,
                            current: Some(entry.path.clone()),
                        });
                    } else {
                        failures.lock().unwrap().extend(one.failures);
                    }
                }
            });
        }
    });
    result.deleted_entries = deleted.load(Ordering::Relaxed);
    result.failures.extend(failures.into_inner().unwrap());
}
