//! Tests of file extents, bitmaps, BitLocker parsing, handle helpers and file placement.
//! Pure, run on every OS, never open a disk.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::DiskError;
use crate::clusters::{BINS, Downsampler};
use crate::model_more::{Run, SpaceClass};
use crate::model_volume::{BitLocker, VolumeId};
use crate::win::backend::{BUDGET, place_with};
use crate::win::bitmap::{self, Piece};
use crate::win::{bitlocker, handle};

fn put(bytes: &mut [u8], at: usize, data: &[u8]) {
    bytes[at..at + data.len()].copy_from_slice(data);
}

#[test]
fn retrieval_pointers_skip_holes_and_join_neighbours() {
    // 4 pieces: data, a hole, data, data that touches the previous one on disk and in the file.
    let mut bytes = vec![0_u8; 16 + 4 * 16];
    put(&mut bytes, 0, &4_u32.to_le_bytes());
    for (index, (next, lcn)) in [(8_i64, 1000_i64), (16, -1), (24, 2000), (32, 2008)]
        .iter()
        .enumerate()
    {
        put(&mut bytes, 16 + index * 16, &next.to_le_bytes());
        put(&mut bytes, 24 + index * 16, &lcn.to_le_bytes());
    }
    let pieces = bitmap::parse_pointers(&bytes).unwrap();
    assert_eq!(pieces[1].lcn, None);
    assert_eq!(
        pieces[3],
        Piece {
            vcn: 24,
            next_vcn: 32,
            lcn: Some(2008)
        }
    );
    let (runs, fragments) = bitmap::runs_of(&pieces, 512);
    assert_eq!(
        runs,
        [
            Run {
                lcn: 1000,
                clusters: 8
            },
            Run {
                lcn: 2000,
                clusters: 16
            }
        ]
    );
    assert_eq!(fragments, 2);
    let (capped, all) = bitmap::runs_of(&pieces, 1);
    assert_eq!(
        (capped.len(), all),
        (1, 2),
        "fragments are counted past the cap"
    );
}

#[test]
fn a_hole_between_two_extents_that_touch_on_disk_keeps_them_apart() {
    let pieces = [
        Piece {
            vcn: 0,
            next_vcn: 4,
            lcn: Some(100),
        },
        Piece {
            vcn: 4,
            next_vcn: 8,
            lcn: None,
        },
        Piece {
            vcn: 8,
            next_vcn: 12,
            lcn: Some(104),
        },
    ];
    assert_eq!(bitmap::runs_of(&pieces, 8).1, 2);
}

#[test]
fn ntfs_data_gives_clusters_and_the_mft() {
    let mut bytes = vec![0_u8; 96];
    put(&mut bytes, 16, &1_000_000_i64.to_le_bytes());
    put(&mut bytes, 44, &4096_u32.to_le_bytes());
    put(&mut bytes, 56, &(4096_i64 * 300).to_le_bytes());
    put(&mut bytes, 64, &786_432_i64.to_le_bytes());
    let data = bitmap::parse_ntfs_data(&bytes).unwrap();
    assert_eq!((data.total_clusters, data.cluster_bytes), (1_000_000, 4096));
    assert_eq!((data.mft.offset, data.mft.size), (786_432, 300));
    assert!(bitmap::parse_dirty(&1_u32.to_le_bytes()).unwrap());
    assert!(!bitmap::parse_dirty(&0_u32.to_le_bytes()).unwrap());
}

#[test]
fn the_bitmap_stream_matches_feeding_the_whole_bitmap_at_once() {
    let total = 100_000_u64;
    let bitmap_bytes: Vec<u8> = (0..total.div_ceil(8))
        .map(|i| (i * 37 % 251) as u8)
        .collect();
    let mut whole = Downsampler::new(total, BINS);
    whole.feed(0, &bitmap_bytes, total);
    let chunk_bytes = 1000_usize;
    let streamed = bitmap::stream_bitmap(total, BINS, |start| {
        let first = (start / 8) as usize;
        let data = &bitmap_bytes[first..(first + chunk_bytes).min(bitmap_bytes.len())];
        let mut reply = vec![0_u8; 16];
        put(&mut reply, 0, &(start as i64).to_le_bytes());
        put(&mut reply, 8, &((total - start) as i64).to_le_bytes());
        reply.extend_from_slice(data);
        Ok(reply)
    })
    .unwrap();
    assert_eq!(streamed, whole.finish());
    let empty = bitmap::stream_bitmap(10, 4, |_| Ok(vec![0; 16]));
    assert_eq!(empty.unwrap(), [0, 0, 0, 0]);
    assert!(bitmap::stream_bitmap(10, 4, |_| Err(DiskError::Timeout)).is_err());
}

#[test]
fn bitlocker_values_scripts_and_output_are_strict() {
    assert_eq!(bitlocker::map_value(1), BitLocker::On);
    assert_eq!(bitlocker::map_value(3), BitLocker::On);
    assert_eq!(bitlocker::map_value(5), BitLocker::On);
    assert_eq!(bitlocker::map_value(2), BitLocker::Off);
    assert_eq!(bitlocker::map_value(6), BitLocker::Locked);
    assert_eq!(bitlocker::map_value(0), BitLocker::Unknown);
    let parsed = bitlocker::parse_output("C=2\r\nD=1\nE=\nxx=1\nF=6\nnoise\n");
    assert_eq!(
        parsed,
        [
            ('C', BitLocker::Off),
            ('D', BitLocker::On),
            ('E', BitLocker::Unknown),
            ('F', BitLocker::Locked)
        ]
    );
    let script = bitlocker::script(&['C', 'd', '\'', 'D']).unwrap();
    assert!(script.contains("'C','D'") && !script.contains("'d'") && !script.contains("''"));
    assert!(bitlocker::script(&['1', 'x']).is_none());
    assert!(bitlocker::read(&[]).is_empty());
}

#[test]
fn the_buffer_grows_on_error_122_and_234_and_gives_up_at_the_limit() {
    let mut sizes = Vec::new();
    let reply = handle::grow(64, |buf| {
        sizes.push(buf.len());
        if buf.len() < 300 {
            Err(122)
        } else {
            buf[0] = 9;
            Ok(5)
        }
    })
    .unwrap();
    assert_eq!(sizes, [64, 128, 256, 512]);
    assert_eq!(reply.len(), 5);
    assert_eq!(reply[0], 9);
    let more = handle::grow(1 << 21, |_| Err(234));
    assert!(more.is_err(), "capped at 4 MiB");
    assert!(matches!(
        handle::grow(64, |_| Err(5)),
        Err(DiskError::Denied { admin_helps: true })
    ));
    assert_eq!(handle::map_error(2), DiskError::NotFound);
    assert_eq!(handle::from_wide(&[104, 105, 0, 120]), "hi");
    assert_eq!(handle::wide("a"), [97, 0]);
}

#[test]
fn control_codes_match_the_windows_headers() {
    use handle::code;
    assert_eq!(code::STORAGE_GET_DEVICE_NUMBER, 2_953_344);
    assert_eq!(code::STORAGE_QUERY_PROPERTY, 2_954_240);
    assert_eq!(code::DISK_GET_DRIVE_GEOMETRY_EX, 458_912);
    assert_eq!(code::DISK_GET_DRIVE_LAYOUT_EX, 458_832);
    assert_eq!(code::GET_RETRIEVAL_POINTERS, 589_939);
    assert_eq!(code::GET_VOLUME_BITMAP, 589_935);
    assert_eq!(code::GET_NTFS_VOLUME_DATA, 589_924);
    assert_eq!(code::IS_VOLUME_DIRTY, 589_944);
    assert_eq!(code::VOLUME_GET_VOLUME_DISK_EXTENTS, 5_636_096);
}

#[test]
fn placement_counts_skips_honors_the_budget_and_stops() {
    let volume = VolumeId("v".to_owned());
    let files: Vec<(PathBuf, SpaceClass, u64)> = (0..10)
        .map(|i| (PathBuf::from(format!("f{i}")), SpaceClass::Easy, 100 + i))
        .collect();
    let runs = |path: &Path| -> Result<(Vec<Run>, u32), DiskError> {
        if path.ends_with("f3") {
            Err(DiskError::NotFound)
        } else {
            Ok((
                vec![Run {
                    lcn: 5,
                    clusters: 2,
                }],
                1,
            ))
        }
    };
    let stop = AtomicBool::new(false);
    let mut calls = Vec::new();
    let map = place_with(
        &volume,
        (4096, 1000),
        &files,
        &runs,
        &stop,
        &mut || false,
        &mut |d, t| calls.push((d, t)),
    )
    .unwrap();
    assert_eq!((map.sampled, map.skipped, map.files.len()), (10, 1, 9));
    assert_eq!((map.total_clusters, map.cluster_bytes), (1000, 4096));
    assert_eq!(calls.first(), Some(&(0, 10)));
    assert_eq!(calls.last(), Some(&(10, 10)));
    let mut left = 4;
    let mut expire = move || {
        left -= 1;
        left < 0
    };
    let short = place_with(
        &volume,
        (4096, 1000),
        &files,
        &runs,
        &stop,
        &mut expire,
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(
        short.sampled, 4,
        "the budget ended the run with what was placed"
    );
    stop.store(true, Ordering::Relaxed);
    let cancelled = place_with(
        &volume,
        (4096, 1000),
        &files,
        &runs,
        &stop,
        &mut || false,
        &mut |_, _| {},
    );
    assert_eq!(cancelled.unwrap_err(), DiskError::Cancelled);
    assert_eq!(BUDGET.as_secs(), 10);
}
