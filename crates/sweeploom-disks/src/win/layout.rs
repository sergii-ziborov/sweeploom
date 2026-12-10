//! Partition layout parsing and free-gap computation. Owner: D1.
//!
//! `parse_layout` reads the bytes of `IOCTL_DISK_GET_DRIVE_LAYOUT_EX` and compiles on every OS.
//! `free_extents` is pure and follows the usable-area rules of section 5.1.

use super::handle::{guid_at, i64_at, u8_at, u16_at, u32_at, u64_at};
use crate::DiskError;
use crate::kinds;
use crate::model::{Extent, PartKind, Partition, TableStyle};

const MIB: u64 = 1 << 20;
/// Gaps smaller than this are alignment slack, not space a user can use.
pub const MIN_FREE: u64 = 16 * MIB;
const HEADER: usize = 48;
const ENTRY: usize = 144;

/// What `IOCTL_DISK_GET_DRIVE_LAYOUT_EX` said, without volumes.
#[derive(Clone, Debug, PartialEq)]
pub struct RawLayout {
    /// Partition table style.
    pub style: TableStyle,
    /// GPT disk GUID, lowercase.
    pub gpt_guid: Option<String>,
    /// MBR disk signature.
    pub mbr_signature: Option<u32>,
    /// GPT usable area, in bytes.
    pub usable: Option<Extent>,
    /// Partitions in table order, volumes empty.
    pub partitions: Vec<Partition>,
}

impl RawLayout {
    /// `DiskId.unique` for this layout, or `None` for a disk without a table.
    #[must_use]
    pub fn unique(&self) -> Option<String> {
        match self.style {
            TableStyle::Gpt => self.gpt_guid.clone(),
            TableStyle::Mbr => self.mbr_signature.map(|sig| format!("mbr:{sig:08x}")),
            TableStyle::Raw => None,
        }
    }
}

/// Parse the `DRIVE_LAYOUT_INFORMATION_EX` bytes. Unused entries (length 0) are dropped.
pub fn parse_layout(bytes: &[u8]) -> Result<RawLayout, DiskError> {
    let style = match u32_at(bytes, 0)? {
        0 => TableStyle::Mbr,
        1 => TableStyle::Gpt,
        2 => TableStyle::Raw,
        other => {
            return Err(DiskError::Parse(format!(
                "Unknown partition style {other}."
            )));
        }
    };
    let count = u32_at(bytes, 4)? as usize;
    let mut layout = RawLayout {
        style,
        gpt_guid: None,
        mbr_signature: None,
        usable: None,
        partitions: Vec::new(),
    };
    match style {
        TableStyle::Mbr => layout.mbr_signature = Some(u32_at(bytes, 8)?),
        TableStyle::Gpt => {
            layout.gpt_guid = Some(kinds::guid_from_le_bytes(guid_at(bytes, 8)?));
            let start = i64_at(bytes, 24)?.max(0) as u64;
            let length = i64_at(bytes, 32)?.max(0) as u64;
            layout.usable = Some(Extent::new(start, length));
        }
        TableStyle::Raw => return Ok(layout),
    }
    if bytes.len() < HEADER + count.saturating_mul(ENTRY) {
        return Err(DiskError::Parse(
            "The partition table reply is cut short.".to_owned(),
        ));
    }
    for index in 0..count {
        if let Some(part) = parse_entry(&bytes[HEADER + index * ENTRY..][..ENTRY], style)? {
            layout.partitions.push(part);
        }
    }
    Ok(layout)
}

fn parse_entry(entry: &[u8], style: TableStyle) -> Result<Option<Partition>, DiskError> {
    let offset = i64_at(entry, 8)?.max(0) as u64;
    let length = i64_at(entry, 16)?.max(0) as u64;
    if length == 0 || u32_at(entry, 0)? > 1 {
        return Ok(None);
    }
    let number = u32_at(entry, 24)?;
    let extent = Extent::new(offset, length);
    if style == TableStyle::Gpt {
        let type_id = kinds::guid_from_le_bytes(guid_at(entry, 32)?);
        let units: Vec<u16> = (0..36)
            .map(|index| u16_at(entry, 72 + index * 2))
            .collect::<Result<_, _>>()?;
        return Ok(Some(Partition {
            number,
            extent,
            kind: kinds::kind_of_gpt(&type_id),
            type_id,
            guid: Some(kinds::guid_from_le_bytes(guid_at(entry, 48)?)),
            name: super::handle::from_wide(&units).trim().to_owned(),
            attributes: u64_at(entry, 64)?,
            volume: None,
        }));
    }
    let byte = u8_at(entry, 32)?;
    Ok(Some(Partition {
        number,
        extent,
        kind: kinds::kind_of_mbr(byte),
        type_id: kinds::mbr_type_id(byte),
        guid: None,
        name: String::new(),
        attributes: u64::from(u8_at(entry, 33)? != 0),
        volume: None,
    }))
}

/// Partition kinds that mean the disk is a dynamic or Storage Spaces member, with the
/// matching `Managed` value.
#[must_use]
pub fn managed_of(partitions: &[Partition]) -> Option<crate::model::Managed> {
    use crate::model::Managed;
    partitions.iter().find_map(|part| match part.kind {
        PartKind::LdmData | PartKind::LdmMetadata => Some(Managed::Dynamic),
        PartKind::StorageSpaces => Some(Managed::StorageSpaces),
        _ => None,
    })
}

fn align_up(value: u64) -> u64 {
    value.div_ceil(MIB).saturating_mul(MIB)
}

/// Usable area of a disk when the table did not say: from 1 MiB, to 33 sectors before the
/// end on GPT (the backup table), to the end on MBR, nothing without a table.
fn default_usable(size: u64, style: TableStyle) -> Option<Extent> {
    let end = match style {
        TableStyle::Gpt => size.saturating_sub(33 * 512),
        TableStyle::Mbr => size,
        TableStyle::Raw => return None,
    };
    Some(Extent::new(MIB, end.saturating_sub(MIB)))
}

/// Unallocated gaps of at least 16 MiB on a disk of `size` bytes. Gap edges are aligned
/// to 1 MiB (start up, end down), so what is returned is what a new partition could use.
#[must_use]
pub fn free_extents(size: u64, style: TableStyle, partitions: &[Partition]) -> Vec<Extent> {
    default_usable(size, style).map_or_else(Vec::new, |usable| free_in(usable, partitions))
}

/// Like [`free_extents`], inside a known usable area (the GPT header's, rounded up to 1 MiB).
#[must_use]
pub fn free_in(usable: Extent, partitions: &[Partition]) -> Vec<Extent> {
    let mut spans: Vec<Extent> = partitions.iter().map(|part| part.extent).collect();
    spans.sort_by_key(|span| span.offset);
    let end = usable.end();
    let mut gaps = Vec::new();
    let mut cursor = align_up(usable.offset);
    let mut push = |from: u64, to: u64| {
        let (from, to) = (align_up(from), to / MIB * MIB);
        if to > from && to - from >= MIN_FREE {
            gaps.push(Extent::new(from, to - from));
        }
    };
    for span in spans {
        if span.offset > cursor {
            push(cursor, span.offset.min(end));
        }
        cursor = cursor.max(span.end());
    }
    if end > cursor {
        push(cursor, end);
    }
    gaps
}

/// Read the layout of an open disk handle.
#[cfg(windows)]
pub fn read(handle: &super::handle::Handle) -> Result<RawLayout, DiskError> {
    let bytes = super::handle::ioctl(
        handle,
        super::handle::code::DISK_GET_DRIVE_LAYOUT_EX,
        &[],
        2048,
    )?;
    parse_layout(&bytes)
}
