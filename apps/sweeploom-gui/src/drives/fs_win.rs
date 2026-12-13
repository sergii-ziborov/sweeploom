//! `WinFs`: wraps the engine's file system and overrides the one method that needs a Windows
//! call, `replace_with_backup` (`ReplaceFileW` through `sweeploom_devices::replace_file`).
//!
//! The engine stays free of FFI. If `ReplaceFileW` cannot do it on this volume (R16: exFAT/FAT
//! attribute or ACL cases), the engine's own rename pair is used instead, and the half-done
//! state `ReplaceFileW` reports is repaired first.

use std::io;
use std::path::Path;
use std::time::SystemTime;

use sweeploom_drivesync::{Entry, Meta, TargetFs, WriteSync};

/// `ERROR_UNABLE_TO_REMOVE_REPLACED`: nothing changed.
const UNABLE_TO_REMOVE_REPLACED: i32 = 1175;
/// `ERROR_UNABLE_TO_MOVE_REPLACEMENT`: with a backup name, nothing changed.
const UNABLE_TO_MOVE_REPLACEMENT: i32 = 1176;
/// `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`: the old file is already in the backup, the new one
/// still has its `.part` name.
const UNABLE_TO_MOVE_REPLACEMENT_2: i32 = 1177;

type Replacer = fn(&Path, &Path, Option<&Path>) -> io::Result<()>;

/// The engine's file system, with Windows' atomic replace.
pub(crate) struct WinFs<F> {
    inner: F,
    replace: Replacer,
}

impl<F: TargetFs> WinFs<F> {
    /// Wrap `inner`; replace through `sweeploom_devices::replace_file`.
    pub(crate) fn new(inner: F) -> Self {
        Self::with_replacer(inner, sweeploom_devices::replace_file)
    }

    /// Wrap `inner` with another replace function (tests script its failures).
    pub(crate) fn with_replacer(inner: F, replace: Replacer) -> Self {
        Self { inner, replace }
    }
}

impl<F: TargetFs> TargetFs for WinFs<F> {
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        self.inner.create_part(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.inner.rename(from, to)
    }

    fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()> {
        match (self.replace)(final_, part, Some(backup)) {
            Err(error) => match error.raw_os_error() {
                Some(UNABLE_TO_REMOVE_REPLACED | UNABLE_TO_MOVE_REPLACEMENT) => {
                    self.inner.replace_with_backup(final_, part, backup)
                }
                Some(UNABLE_TO_MOVE_REPLACEMENT_2) => match self.inner.metadata(final_) {
                    // The old file is in the backup already: put the new one in place.
                    Err(gone) if gone.kind() == io::ErrorKind::NotFound => {
                        self.inner.rename(part, final_)
                    }
                    _ => self.inner.replace_with_backup(final_, part, backup),
                },
                _ => Err(error),
            },
            done => done,
        }
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.inner.remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        self.inner.create_dir_all(path)
    }

    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        self.inner.metadata(path)
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        self.inner.read_dir(path)
    }

    /// The real number from the OS (the engine's `StdFs` only knows "unknown"), asked of the
    /// nearest folder that exists, so a target folder not made yet still gets an answer.
    fn free_space(&self, path: &Path) -> io::Result<u64> {
        let mut last = None;
        for at in path.ancestors().filter(|at| !at.as_os_str().is_empty()) {
            match sweeploom_devices::free_space(at) {
                Ok(free) => return Ok(free),
                Err(error) => last = Some(error),
            }
        }
        match last {
            Some(error) => Err(error),
            None => self.inner.free_space(path),
        }
    }

    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()> {
        self.inner.set_mtime(path, mtime)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;

    use super::*;

    /// A file system on std that does the rename pair, like the engine's `StdFs`.
    struct PlainFs;

    struct Part(fs::File);

    impl Write for Part {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    impl WriteSync for Part {
        fn sync_all(&mut self) -> io::Result<()> {
            self.0.sync_all()
        }
    }

    impl TargetFs for PlainFs {
        fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
            Ok(Box::new(Part(fs::File::create(path)?)))
        }
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            fs::rename(from, to)
        }
        fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()> {
            fs::rename(final_, backup)?;
            fs::rename(part, final_)
        }
        fn remove_file(&self, path: &Path) -> io::Result<()> {
            fs::remove_file(path)
        }
        fn create_dir_all(&self, path: &Path) -> io::Result<()> {
            fs::create_dir_all(path)
        }
        fn metadata(&self, path: &Path) -> io::Result<Meta> {
            let m = fs::metadata(path)?;
            Ok(Meta {
                is_dir: m.is_dir(),
                size: m.len(),
                mtime: m.modified()?,
            })
        }
        fn read_dir(&self, _: &Path) -> io::Result<Vec<Entry>> {
            Ok(Vec::new())
        }
        fn free_space(&self, _: &Path) -> io::Result<u64> {
            Ok(u64::MAX)
        }
        fn set_mtime(&self, _: &Path, _: SystemTime) -> io::Result<()> {
            Ok(())
        }
    }

    /// Fails like `ReplaceFileW` with OS error `CODE`, after the half-step that code reports.
    fn flaky<const CODE: i32>(
        final_: &Path,
        _part: &Path,
        backup: Option<&Path>,
    ) -> io::Result<()> {
        if CODE == UNABLE_TO_MOVE_REPLACEMENT_2 {
            fs::rename(final_, backup.unwrap())?;
        }
        Err(io::Error::from_raw_os_error(CODE))
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sl-fswin-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let (fin, part, backup) = (dir.join("f.txt"), dir.join("f.part"), dir.join("f.bak"));
        fs::write(&fin, "old").unwrap();
        fs::write(&part, "new").unwrap();
        (fin, part, backup)
    }

    fn check_swapped(fs_under_test: &WinFs<PlainFs>, name: &str) {
        let dir = dir(name);
        let (fin, part, backup) = files(&dir);
        fs_under_test
            .replace_with_backup(&fin, &part, &backup)
            .unwrap();
        assert_eq!(fs::read_to_string(&fin).unwrap(), "new", "{name}");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "old", "{name}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_real_replace_keeps_the_old_file_in_the_backup() {
        check_swapped(&WinFs::new(PlainFs), "real");
    }

    #[test]
    fn both_nothing_changed_codes_fall_back_to_the_rename_pair() {
        check_swapped(
            &WinFs::with_replacer(PlainFs, flaky::<UNABLE_TO_REMOVE_REPLACED>),
            "code1175",
        );
        check_swapped(
            &WinFs::with_replacer(PlainFs, flaky::<UNABLE_TO_MOVE_REPLACEMENT>),
            "code1176",
        );
    }

    #[test]
    fn the_half_done_code_puts_the_part_in_place_without_losing_the_old_file() {
        check_swapped(
            &WinFs::with_replacer(PlainFs, flaky::<UNABLE_TO_MOVE_REPLACEMENT_2>),
            "half",
        );
    }

    #[test]
    fn another_error_is_returned_unchanged_and_nothing_is_touched() {
        let dir = dir("other");
        let (fin, part, backup) = files(&dir);
        let error = WinFs::with_replacer(PlainFs, flaky::<5>)
            .replace_with_backup(&fin, &part, &backup)
            .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(5));
        assert_eq!(fs::read_to_string(&fin).unwrap(), "old");
        assert!(part.exists() && !backup.exists());
        let _ = fs::remove_dir_all(dir);
    }
}
