//! Layout fingerprint shared by the GUI and the helper. Owner: D2.
//!
//! FNV-1a 64 over a canonical text of one disk: `unique|size|style|`, then for every
//! partition sorted by offset `offset,size,type_id,guid,fs,label,letters;`. Free and used
//! bytes are not part of it: they change every second.
//!
//! BitLocker state is left out on purpose (a deviation from the spec's text): the state
//! comes from an enrichment step that a fresh `snapshot()` does not run, so the GUI's
//! re-check and the helper's read would always disagree with the plan. A change in
//! BitLocker is caught by the safety rules on the enriched snapshot and, for every
//! destructive operation, by the helper's `-FVE-FS-` boot sector guard.

use std::fmt::Write as _;

use crate::model::{Disk, TableStyle};
use crate::model_volume::FsKind;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64 of `bytes`.
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// Stable name of a file system family for the canonical text.
#[must_use]
pub const fn fs_word(fs: FsKind) -> &'static str {
    match fs {
        FsKind::Ntfs => "ntfs",
        FsKind::Refs => "refs",
        FsKind::Fat32 => "fat32",
        FsKind::Fat => "fat",
        FsKind::ExFat => "exfat",
        FsKind::Raw => "raw",
        FsKind::Other => "other",
        FsKind::Unreadable => "unreadable",
    }
}

const fn style_word(style: TableStyle) -> &'static str {
    match style {
        TableStyle::Gpt => "gpt",
        TableStyle::Mbr => "mbr",
        TableStyle::Raw => "raw",
    }
}

/// The text the fingerprint hashes. Public so tests and logs can show it.
#[must_use]
pub fn canonical(disk: &Disk) -> String {
    let mut text = format!(
        "{}|{}|{}|",
        disk.id.unique,
        disk.size,
        style_word(disk.style)
    );
    let mut parts: Vec<_> = disk.partitions.iter().collect();
    parts.sort_by_key(|part| (part.extent.offset, part.extent.size));
    for part in parts {
        let (fs, label, letters) = part.volume.as_ref().map_or_else(
            || (String::new(), String::new(), String::new()),
            |volume| {
                (
                    fs_word(volume.fs).to_owned(),
                    volume.label.replace([',', ';', '|'], "_"),
                    volume.letters.iter().collect::<String>(),
                )
            },
        );
        let _ = write!(
            text,
            "{},{},{},{},{fs},{label},{letters};",
            part.extent.offset,
            part.extent.size,
            part.type_id,
            part.guid.as_deref().unwrap_or(""),
        );
    }
    text
}

/// Hex fingerprint (16 characters) of one disk's layout. Free and used bytes are not part of it.
#[must_use]
pub fn of_disk(disk: &Disk) -> String {
    format!("{:016x}", fnv1a(canonical(disk).as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_data::{disk0, disk1};
    use crate::model_volume::BitLocker;

    #[test]
    fn fnv_matches_the_reference_vectors() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn sixteen_hex_chars_and_different_disks_differ() {
        let (a, b) = (of_disk(&disk0()), of_disk(&disk1()));
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert_eq!(a, of_disk(&disk0()), "deterministic");
    }

    #[test]
    fn partition_order_in_the_input_does_not_matter() {
        let disk = disk1();
        let mut shuffled = disk.clone();
        shuffled.partitions.reverse();
        assert_eq!(of_disk(&disk), of_disk(&shuffled));
    }

    #[test]
    fn layout_changes_change_it() {
        let base = of_disk(&disk1());
        let edits: [fn(&mut Disk); 7] = [
            |d| d.partitions[2].extent.offset += 1 << 20,
            |d| d.partitions[2].extent.size -= 1 << 20,
            |d| d.partitions[2].type_id = crate::kinds::guid::LINUX_FS.into(),
            |d| d.partitions[2].volume.as_mut().unwrap().label = "Other".into(),
            |d| d.partitions[2].volume.as_mut().unwrap().letters = vec!['F'],
            |d| d.partitions[2].volume.as_mut().unwrap().fs = FsKind::ExFat,
            |d| {
                d.partitions.remove(2);
            },
        ];
        for (index, edit) in edits.iter().enumerate() {
            let mut disk = disk1();
            edit(&mut disk);
            assert_ne!(of_disk(&disk), base, "edit {index}");
        }
    }

    #[test]
    fn free_used_and_bitlocker_enrichment_do_not_change_it() {
        let base = of_disk(&disk0());
        let mut disk = disk0();
        let c = disk.partitions[2].volume.as_mut().unwrap();
        c.free -= 5 << 30;
        c.bitlocker = BitLocker::Unknown;
        disk.free.clear();
        assert_eq!(of_disk(&disk), base);
    }
}
