//! `TargetFs` for the flaky test double, and its part-file writer.

use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use crate::fs::{Entry, Meta, StdFs, TargetFs, WriteSync};
use crate::names::PART_SUFFIX;
use crate::tests_util::FlakyFs;

/// A part file that fails with `kind` once `limit` bytes were written through the whole fs.
pub(crate) struct FlakyWriter {
    file: std::fs::File,
    written: Arc<AtomicU64>,
    limit: Option<u64>,
    kind: io::ErrorKind,
}

impl Write for FlakyWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(limit) = self.limit else {
            return self.file.write(buf);
        };
        let before = self.written.fetch_add(buf.len() as u64, Ordering::SeqCst);
        if before + buf.len() as u64 > limit {
            let room = usize::try_from(limit.saturating_sub(before)).unwrap_or(0);
            self.file.write_all(&buf[..room.min(buf.len())])?;
            return Err(self.kind.into());
        }
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl WriteSync for FlakyWriter {
    fn sync_all(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }
}

impl TargetFs for FlakyFs {
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        self.gate()?;
        self.note(&[path]);
        let file = std::fs::File::create(path)?;
        let manifest = path.to_string_lossy().contains("manifest");
        Ok(Box::new(FlakyWriter {
            file,
            written: self.written.clone(),
            limit: self.fail_write_after.filter(|_| !manifest),
            kind: self.write_error.unwrap_or(io::ErrorKind::Other),
        }))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.gate()?;
        self.note(&[from, to]);
        StdFs.rename(from, to)?;
        let part = from.to_string_lossy().ends_with(PART_SUFFIX)
            && !to.to_string_lossy().contains("manifest");
        if part {
            let n = self.places.fetch_add(1, Ordering::SeqCst) + 1;
            if self.swap_after_places.is_some_and(|max| n >= max) {
                self.swap();
            }
        }
        Ok(())
    }

    fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()> {
        self.gate()?;
        self.note(&[final_, part, backup]);
        if self.split_replace {
            StdFs.rename(final_, backup)?;
            self.swap();
            return Err(io::ErrorKind::NotFound.into());
        }
        StdFs.replace_with_backup(final_, part, backup)?;
        let n = self.places.fetch_add(1, Ordering::SeqCst) + 1;
        if self.swap_after_places.is_some_and(|max| n >= max) {
            self.swap();
        }
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.gate()?;
        self.note(&[path]);
        StdFs.remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        self.gate()?;
        self.note(&[path]);
        StdFs.create_dir_all(path)
    }

    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        self.gate()?;
        StdFs.metadata(path).map(|m| self.shift(m))
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        self.gate()?;
        let list = StdFs.read_dir(path)?;
        Ok(list
            .into_iter()
            .map(|e| Entry {
                meta: self.shift(e.meta),
                name: e.name,
            })
            .collect())
    }

    fn free_space(&self, path: &Path) -> io::Result<u64> {
        self.gate()?;
        Ok(self.free.unwrap_or(StdFs.free_space(path)?))
    }

    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()> {
        self.gate()?;
        self.note(&[path]);
        StdFs.set_mtime(path, mtime)
    }

    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.gate()?;
        StdFs.open_read(path)
    }

    fn open_append(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        self.gate()?;
        self.note(&[path]);
        StdFs.open_append(path)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        self.gate()?;
        self.note(&[path]);
        StdFs.remove_dir(path)
    }
}
