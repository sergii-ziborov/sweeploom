//! Cluster bitmaps and file extents. Owner: D1. Frozen signatures `volume_bitmap` and
//! `is_dirty` (Disks P0).
//!
//! The decoders and the bitmap streaming loop are pure and compile on every OS. `file_runs`
//! needs no admin (access 0 plus backup semantics); `volume_bitmap` and `is_dirty` need read
//! access to the volume and answer `Denied` unless this process is elevated.

use std::path::Path;

#[cfg(test)]
#[path = "tests_io.rs"]
mod tests_io;

use super::handle::{i64_at, u32_at};
use crate::DiskError;
use crate::clusters::Downsampler;
use crate::model::Extent;
use crate::model_more::{ClusterMap, Run};
use crate::model_volume::VolumeId;

/// One piece of a file as `FSCTL_GET_RETRIEVAL_POINTERS` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    /// First virtual cluster.
    pub vcn: u64,
    /// First virtual cluster after the piece.
    pub next_vcn: u64,
    /// First logical cluster, `None` for a hole (sparse or compressed).
    pub lcn: Option<u64>,
}

/// Decode `RETRIEVAL_POINTERS_BUFFER`: count at 0, starting VCN at 8, then `(NextVcn, Lcn)`
/// pairs from byte 16.
pub fn parse_pointers(bytes: &[u8]) -> Result<Vec<Piece>, DiskError> {
    let count = u32_at(bytes, 0)? as usize;
    let mut vcn = i64_at(bytes, 8)?.max(0) as u64;
    let mut pieces = Vec::with_capacity(count.min(4096));
    for index in 0..count {
        let at = 16 + index * 16;
        let next_vcn = i64_at(bytes, at)?.max(0) as u64;
        let lcn = i64_at(bytes, at + 8)?;
        pieces.push(Piece {
            vcn,
            next_vcn,
            lcn: u64::try_from(lcn).ok(),
        });
        vcn = next_vcn;
    }
    Ok(pieces)
}

/// Runs of a file: at most `max_runs` kept, and the number of fragments in all. Holes are
/// skipped; pieces that touch on disk and in the file join into one fragment.
#[must_use]
pub fn runs_of(pieces: &[Piece], max_runs: usize) -> (Vec<Run>, u32) {
    let mut runs: Vec<Run> = Vec::new();
    let mut fragments = 0_u32;
    let mut last_end: Option<(u64, u64)> = None;
    for piece in pieces {
        let Some(lcn) = piece.lcn else { continue };
        let clusters = piece.next_vcn.saturating_sub(piece.vcn);
        if clusters == 0 {
            continue;
        }
        let joins = last_end == Some((piece.vcn, lcn));
        last_end = Some((piece.next_vcn, lcn + clusters));
        if joins {
            // Only a run that was kept can grow; past the cap the fragment is just counted.
            if runs.len() == fragments as usize
                && let Some(run) = runs.last_mut()
            {
                run.clusters += clusters;
            }
            continue;
        }
        fragments = fragments.saturating_add(1);
        if runs.len() < max_runs {
            runs.push(Run { lcn, clusters });
        }
    }
    (runs, fragments)
}

/// What `FSCTL_GET_NTFS_VOLUME_DATA` said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NtfsData {
    /// Clusters on the volume.
    pub total_clusters: u64,
    /// Bytes per cluster.
    pub cluster_bytes: u32,
    /// The master file table, in clusters.
    pub mft: Extent,
}

/// Decode `NTFS_VOLUME_DATA_BUFFER`.
pub fn parse_ntfs_data(bytes: &[u8]) -> Result<NtfsData, DiskError> {
    let cluster_bytes = u32_at(bytes, 44)?;
    let valid = i64_at(bytes, 56)?.max(0) as u64;
    let start = i64_at(bytes, 64)?.max(0) as u64;
    Ok(NtfsData {
        total_clusters: i64_at(bytes, 16)?.max(0) as u64,
        cluster_bytes,
        mft: Extent::new(start, valid.div_ceil(u64::from(cluster_bytes.max(1)))),
    })
}

/// Decode `VOLUME_BITMAP_BUFFER`: the first cluster, the clusters from there to the end of the
/// volume, and the bits that came back.
pub fn parse_bitmap_chunk(bytes: &[u8]) -> Result<(u64, u64, &[u8]), DiskError> {
    let start = i64_at(bytes, 0)?.max(0) as u64;
    let size = i64_at(bytes, 8)?.max(0) as u64;
    Ok((start, size, bytes.get(16..).unwrap_or_default()))
}

/// The dirty flag of `FSCTL_IS_VOLUME_DIRTY`.
pub fn parse_dirty(bytes: &[u8]) -> Result<bool, DiskError> {
    Ok(u32_at(bytes, 0)? & 1 != 0)
}

/// Stream a volume bitmap through a [`Downsampler`]. `fetch(start_lcn)` returns one raw
/// `VOLUME_BITMAP_BUFFER`; the loop asks again from where each reply ended, so the whole
/// bitmap is never in memory.
pub fn stream_bitmap<F>(total: u64, bins: usize, mut fetch: F) -> Result<Vec<u8>, DiskError>
where
    F: FnMut(u64) -> Result<Vec<u8>, DiskError>,
{
    let mut sampler = Downsampler::new(total, bins);
    let mut next = 0_u64;
    while next < total {
        let reply = fetch(next)?;
        let (start, size, data) = parse_bitmap_chunk(&reply)?;
        let bits = size.min(data.len() as u64 * 8);
        if bits == 0 || start.saturating_add(bits) <= next {
            break;
        }
        sampler.feed(start, data, bits);
        next = start + bits;
    }
    Ok(sampler.finish())
}

#[cfg(windows)]
mod sys {
    use super::{
        ClusterMap, DiskError, Path, VolumeId, parse_dirty, parse_ntfs_data, parse_pointers,
        runs_of, stream_bitmap,
    };
    use crate::model_more::Run;
    use crate::win::handle::{ERROR_HANDLE_EOF, Handle, code, ioctl, map_error};
    use crate::win::{host, read, volumes};
    use windows_sys::Win32::Foundation::GENERIC_READ;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

    fn denied_unless_elevated() -> Result<(), DiskError> {
        if host::is_elevated() {
            Ok(())
        } else {
            Err(DiskError::Denied { admin_helps: true })
        }
    }

    fn open_volume(volume: &VolumeId) -> Result<Handle, DiskError> {
        denied_unless_elevated()?;
        Handle::open_with(
            &volumes::open_path(volume),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            0,
        )
    }

    pub fn volume_bitmap(volume: &VolumeId, bins: usize) -> Result<ClusterMap, DiskError> {
        let handle = open_volume(volume)?;
        let ntfs = ioctl(&handle, code::GET_NTFS_VOLUME_DATA, &[], 96)
            .and_then(|bytes| parse_ntfs_data(&bytes))
            .ok();
        let (cluster_bytes, total) = match ntfs {
            Some(data) => (data.cluster_bytes, data.total_clusters),
            None => volumes::geometry(volume).ok_or(DiskError::Unsupported("no cluster size"))?,
        };
        let map = stream_bitmap(total, bins, |start| {
            let mut buf = vec![0_u8; 1 << 20];
            let (written, _more) = handle
                .control_partial(code::GET_VOLUME_BITMAP, &start.to_le_bytes(), &mut buf)
                .map_err(map_error)?;
            buf.truncate(written);
            Ok(buf)
        })?;
        Ok(ClusterMap {
            volume: volume.clone(),
            total_clusters: total,
            cluster_bytes,
            bins: Some(map),
            mft: ntfs.map(|data| data.mft),
            files: Vec::new(),
            sampled: 0,
            skipped: 0,
            taken_ms: read::now_ms(),
        })
    }

    pub fn is_dirty(volume: &VolumeId) -> Result<bool, DiskError> {
        let handle = open_volume(volume)?;
        parse_dirty(&ioctl(&handle, code::IS_VOLUME_DIRTY, &[], 4)?)
    }

    pub fn file_runs(path: &Path, max_runs: usize) -> Result<(Vec<Run>, u32), DiskError> {
        let handle = Handle::open_with(
            &path.to_string_lossy(),
            0,
            SHARE_ALL,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )?;
        let mut pieces = Vec::new();
        let mut start = 0_i64;
        for _ in 0..1000 {
            let mut buf = vec![0_u8; 64 * 1024];
            match handle.control_partial(
                code::GET_RETRIEVAL_POINTERS,
                &start.to_le_bytes(),
                &mut buf,
            ) {
                Ok((written, more)) => {
                    let got = parse_pointers(&buf[..written])?;
                    let Some(last) = got.last() else { break };
                    start = last.next_vcn as i64;
                    pieces.extend(got);
                    if !more {
                        break;
                    }
                }
                Err(ERROR_HANDLE_EOF) => break,
                Err(error) => return Err(map_error(error)),
            }
        }
        Ok(runs_of(&pieces, max_runs))
    }
}

/// Downsampled bitmap of `volume` into `bins`. `Denied` unless this process is elevated.
#[cfg(windows)]
pub fn volume_bitmap(volume: &VolumeId, bins: usize) -> Result<ClusterMap, DiskError> {
    sys::volume_bitmap(volume, bins)
}

/// The volume's dirty bit (`FSCTL_IS_VOLUME_DIRTY`). Needs read access.
#[cfg(windows)]
pub fn is_dirty(volume: &VolumeId) -> Result<bool, DiskError> {
    sys::is_dirty(volume)
}

/// Extents of one file: at most `max_runs` runs and the total fragment count.
#[cfg(windows)]
pub fn file_runs(path: &Path, max_runs: usize) -> Result<(Vec<Run>, u32), DiskError> {
    sys::file_runs(path, max_runs)
}

/// Windows only.
#[cfg(not(windows))]
pub fn volume_bitmap(_volume: &VolumeId, _bins: usize) -> Result<ClusterMap, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}

/// Windows only.
#[cfg(not(windows))]
pub fn is_dirty(_volume: &VolumeId) -> Result<bool, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}

/// Windows only.
#[cfg(not(windows))]
pub fn file_runs(_path: &Path, _max_runs: usize) -> Result<(Vec<Run>, u32), DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}
