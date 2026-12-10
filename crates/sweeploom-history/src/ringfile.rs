//! Fixed-record ring files: the on-disk form of metric history. Frozen (M0).
//!
//! One little-endian file per ring. A damaged file is renamed to `*.bad` (one kept), the ring
//! starts empty and nothing panics. Header, 96 bytes: magic `SLRG` (4), version u16 = 1, kind u16,
//! record size u16, tier u8 (0 minute, 1 hour), reserved u8, cap u32, next u32 (< cap), len u32
//! (<= cap), written-at u32 (unix seconds), reserved u32, id (64 bytes UTF-8, zero padded). Then
//! `cap` records of `R::SIZE` bytes in slot order.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Size of the file header.
pub const HEADER: usize = 96;
const MAGIC: &[u8; 4] = b"SLRG";
const VERSION: u16 = 1;
const ID_BYTES: usize = 64;

/// A fixed-size record that can live in a ring file.
pub trait Record: Copy + Default {
    /// Bytes on disk.
    const SIZE: usize;
    /// Record kind: 1 host, 2 disk, 3 volume.
    const KIND: u16;
    /// Unix seconds of the bucket start.
    fn at(&self) -> u32;
    /// Write exactly `SIZE` bytes into `out`.
    fn write(&self, out: &mut [u8]);
    /// Read a record. Never panics on any `SIZE` bytes.
    fn read(bytes: &[u8]) -> Self;
}

/// A ring buffer of records: the newest overwrites the oldest once full.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring<R> {
    cap: usize,
    next: usize,
    len: usize,
    slots: Vec<R>,
}

impl<R: Record> Ring<R> {
    /// An empty ring holding at most `cap` records (at least one).
    #[must_use]
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            next: 0,
            len: 0,
            slots: vec![R::default(); cap],
        }
    }

    /// Add the newest record.
    pub fn push(&mut self, record: R) {
        self.slots[self.next] = record;
        self.next = (self.next + 1) % self.cap;
        self.len = (self.len + 1).min(self.cap);
    }

    /// The newest record, to fold more data into it.
    pub fn last_mut(&mut self) -> Option<&mut R> {
        if self.len == 0 {
            return None;
        }
        let at = (self.next + self.cap - 1) % self.cap;
        Some(&mut self.slots[at])
    }

    /// Records from the oldest to the newest.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &R> {
        let start = (self.next + self.cap - self.len) % self.cap;
        let first = (self.cap - start).min(self.len);
        self.slots[start..start + first]
            .iter()
            .chain(self.slots[..self.len - first].iter())
    }

    /// Records whose bucket starts at or after `at` (unix seconds).
    pub fn since(&self, at: u32) -> impl Iterator<Item = &R> {
        self.iter().filter(move |record| record.at() >= at)
    }

    /// Records held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// No records held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Most records the ring keeps.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.cap
    }
}

/// FNV-1a 64-bit hash, used for file names.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// `dir/prefix-<fnv1a64 of id as 16 hex digits>.m.ring` (tier 0) or `.h.ring` (tier 1).
#[must_use]
pub fn series_file(dir: &Path, prefix: &str, id: &str, tier: u8) -> PathBuf {
    let ext = if tier == 0 { "m" } else { "h" };
    dir.join(format!(
        "{prefix}-{:016x}.{ext}.ring",
        fnv1a64(id.as_bytes())
    ))
}

/// The id as stored: at most 64 bytes, cut on a character boundary, zero padded.
fn id_field(id: &str) -> [u8; ID_BYTES] {
    let mut end = id.len().min(ID_BYTES);
    while !id.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = [0; ID_BYTES];
    out[..end].copy_from_slice(&id.as_bytes()[..end]);
    out
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Parse `bytes` into a ring of capacity `cap`, or `None` when anything is wrong.
fn parse<R: Record>(bytes: &[u8], id: &str, tier: u8, cap: usize) -> Option<Ring<R>> {
    if bytes.len() < HEADER || &bytes[..4] != MAGIC || u16_at(bytes, 4) != VERSION {
        return None;
    }
    let (kind, size) = (u16_at(bytes, 6), usize::from(u16_at(bytes, 8)));
    let file_cap = u32_at(bytes, 12) as usize;
    let (next, len) = (u32_at(bytes, 16) as usize, u32_at(bytes, 20) as usize);
    if kind != R::KIND || size != R::SIZE || bytes[10] != tier || file_cap == 0 {
        return None;
    }
    if next >= file_cap || len > file_cap || bytes[32..HEADER] != id_field(id) {
        return None;
    }
    if bytes.len() != HEADER + file_cap.checked_mul(size)? {
        return None;
    }
    let record = |slot: usize| R::read(&bytes[HEADER + slot * size..HEADER + (slot + 1) * size]);
    let start = (next + file_cap - len) % file_cap;
    let mut ring = Ring::new(cap);
    for step in 0..len {
        ring.push(record((start + step) % file_cap));
    }
    Some(ring)
}

/// Load a ring. A missing file is an empty ring. A damaged file is renamed to `*.bad` (replacing an
/// older one) and the ring starts empty. A file written with another capacity keeps its newest
/// records that fit.
#[must_use]
pub fn load<R: Record>(path: &Path, id: &str, tier: u8, cap: usize) -> Ring<R> {
    let Ok(bytes) = fs::read(path) else {
        return Ring::new(cap);
    };
    parse(&bytes, id, tier, cap).unwrap_or_else(|| {
        let mut bad = path.as_os_str().to_owned();
        bad.push(".bad");
        let _ = fs::remove_file(&bad);
        let _ = fs::rename(path, &bad);
        Ring::new(cap)
    })
}

/// Write the whole ring to a temporary file, sync it, and rename it over `path`. A failure leaves
/// the old file in place.
pub fn save_atomic<R: Record>(path: &Path, id: &str, tier: u8, ring: &Ring<R>) -> io::Result<()> {
    let mut out = vec![0_u8; HEADER + ring.cap * R::SIZE];
    out[..4].copy_from_slice(MAGIC);
    out[4..6].copy_from_slice(&VERSION.to_le_bytes());
    out[6..8].copy_from_slice(&R::KIND.to_le_bytes());
    out[8..10].copy_from_slice(
        &u16::try_from(R::SIZE)
            .map_err(io::Error::other)?
            .to_le_bytes(),
    );
    out[10] = tier;
    out[12..16].copy_from_slice(&(ring.cap as u32).to_le_bytes());
    out[16..20].copy_from_slice(&(ring.next as u32).to_le_bytes());
    out[20..24].copy_from_slice(&(ring.len as u32).to_le_bytes());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    out[24..28].copy_from_slice(&u32::try_from(now).unwrap_or(u32::MAX).to_le_bytes());
    out[32..HEADER].copy_from_slice(&id_field(id));
    for (slot, record) in ring.slots.iter().enumerate() {
        record.write(&mut out[HEADER + slot * R::SIZE..HEADER + (slot + 1) * R::SIZE]);
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let written = File::create(&temp).and_then(|mut file| {
        file.write_all(&out)?;
        file.sync_all()
    });
    match written.and_then(|()| fs::rename(&temp, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

#[cfg(test)]
#[path = "ringfile_tests.rs"]
mod tests;
