//! Per-disk device properties: model, bus, SSD or HDD, TRIM, size. Owner: D1.
//!
//! The `parse_*` functions read the bytes of the storage queries and compile on every OS.
//! `read_disk` opens `\\.\PhysicalDriveN` with access 0 and fills a `Disk`, partitions included.

use super::handle::{i64_at, u8_at, u32_at};
use crate::DiskError;
use crate::model::{Bus, Disk, Media};

/// Property ids of `IOCTL_STORAGE_QUERY_PROPERTY`.
pub mod prop {
    /// `StorageDeviceProperty`.
    pub const DEVICE: u32 = 0;
    /// `StorageAccessAlignmentProperty`.
    pub const ALIGNMENT: u32 = 6;
    /// `StorageDeviceSeekPenaltyProperty`.
    pub const SEEK_PENALTY: u32 = 7;
    /// `StorageDeviceTrimProperty`.
    pub const TRIM: u32 = 8;
    /// `StorageDeviceProtocolSpecificProperty`.
    pub const PROTOCOL: u32 = 50;
    /// `StorageDeviceTemperatureProperty`.
    pub const TEMPERATURE: u32 = 52;
}

/// The `STORAGE_PROPERTY_QUERY` bytes for a standard query of property `id`.
#[must_use]
pub fn query(id: u32) -> [u8; 12] {
    let mut bytes = [0_u8; 12];
    bytes[..4].copy_from_slice(&id.to_le_bytes());
    bytes
}

/// What `StorageDeviceProperty` said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    /// Vendor text, trimmed.
    pub vendor: String,
    /// Product text, trimmed.
    pub product: String,
    /// Firmware revision, trimmed.
    pub revision: String,
    /// Serial number, trimmed.
    pub serial: Option<String>,
    /// `STORAGE_BUS_TYPE` value.
    pub bus_code: u32,
    /// `RemovableMedia`.
    pub removable: bool,
}

fn text_at(bytes: &[u8], offset: u32) -> String {
    let start = offset as usize;
    if start == 0 || start >= bytes.len() {
        return String::new();
    }
    let end = bytes[start..]
        .iter()
        .position(|&byte| byte == 0)
        .map_or(bytes.len(), |len| start + len);
    String::from_utf8_lossy(&bytes[start..end])
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_owned()
}

/// Parse `STORAGE_DEVICE_DESCRIPTOR`.
pub fn parse_descriptor(bytes: &[u8]) -> Result<Descriptor, DiskError> {
    let serial = text_at(bytes, u32_at(bytes, 24)?);
    Ok(Descriptor {
        vendor: text_at(bytes, u32_at(bytes, 12)?),
        product: text_at(bytes, u32_at(bytes, 16)?),
        revision: text_at(bytes, u32_at(bytes, 20)?),
        serial: (!serial.is_empty()).then_some(serial),
        bus_code: u32_at(bytes, 28)?,
        removable: u8_at(bytes, 10)? != 0,
    })
}

/// Model text for the UI: vendor and product, without the "ATA" every SATA disk reports.
#[must_use]
pub fn model_of(descriptor: &Descriptor) -> String {
    let vendor = descriptor.vendor.as_str();
    let vendor = if vendor.eq_ignore_ascii_case("ATA") || vendor.eq_ignore_ascii_case("NVMe") {
        ""
    } else {
        vendor
    };
    let product = descriptor.product.as_str();
    let joined = if product
        .to_ascii_lowercase()
        .starts_with(&vendor.to_ascii_lowercase())
    {
        product.to_owned()
    } else {
        format!("{vendor} {product}")
    };
    let joined = joined.trim().to_owned();
    if joined.is_empty() {
        "Disk".to_owned()
    } else {
        joined
    }
}

/// `STORAGE_BUS_TYPE` to [`Bus`].
#[must_use]
pub fn bus_of(code: u32) -> Bus {
    match code {
        17 => Bus::Nvme,
        3 | 11 => Bus::Sata,
        10 => Bus::Sas,
        1 | 9 => Bus::Scsi,
        7 => Bus::Usb,
        12 | 13 => Bus::Sd,
        14 | 15 => Bus::Virtual,
        8 => Bus::Raid,
        16 => Bus::Other("Storage Spaces".to_owned()),
        other => Bus::Other(format!("bus {other}")),
    }
}

/// The boolean at byte 8 of `DEVICE_SEEK_PENALTY_DESCRIPTOR` and `DEVICE_TRIM_DESCRIPTOR`.
pub fn parse_flag(bytes: &[u8]) -> Result<bool, DiskError> {
    Ok(u8_at(bytes, 8)? != 0)
}

/// Disk size and logical sector size from `DISK_GEOMETRY_EX`.
pub fn parse_geometry(bytes: &[u8]) -> Result<(u64, u32), DiskError> {
    let sector = u32_at(bytes, 20)?;
    let size = i64_at(bytes, 24)?.max(0) as u64;
    Ok((size, sector))
}

/// Logical and physical sector size from `STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR`.
pub fn parse_alignment(bytes: &[u8]) -> Result<(u32, u32), DiskError> {
    Ok((u32_at(bytes, 16)?, u32_at(bytes, 20)?))
}

/// Disk number from `STORAGE_DEVICE_NUMBER`.
pub fn parse_number(bytes: &[u8]) -> Result<u32, DiskError> {
    u32_at(bytes, 4)
}

/// `(read_only, offline)` from `GET_DISK_ATTRIBUTES`.
pub fn parse_attributes(bytes: &[u8]) -> Result<(bool, bool), DiskError> {
    let attributes = u32_at(bytes, 8)?;
    Ok((attributes & 2 != 0, attributes & 1 != 0))
}

/// SSD, HDD or unknown from the seek-penalty answer.
#[must_use]
pub fn media_of(seek_penalty: Option<bool>) -> Media {
    match seek_penalty {
        Some(true) => Media::Hdd,
        Some(false) => Media::Ssd,
        None => Media::Unknown,
    }
}

/// `\\.\PhysicalDriveN`.
#[must_use]
pub fn path_of(number: u32) -> String {
    format!(r"\\.\PhysicalDrive{number}")
}

/// Read `\\.\PhysicalDrive{number}` with access 0 and fill a `Disk`, partitions without volumes.
#[cfg(windows)]
pub fn read_disk(number: u32) -> Result<Disk, DiskError> {
    use super::handle::{Handle, code, ioctl};
    let handle = Handle::open_query(&path_of(number))?;
    let property = |id: u32| ioctl(&handle, code::STORAGE_QUERY_PROPERTY, &query(id), 512);
    let descriptor = parse_descriptor(&property(prop::DEVICE)?)?;
    let seek_penalty = property(prop::SEEK_PENALTY)
        .and_then(|bytes| parse_flag(&bytes))
        .ok();
    let alignment = property(prop::ALIGNMENT)
        .and_then(|bytes| parse_alignment(&bytes))
        .ok();
    let bus = bus_of(descriptor.bus_code);
    let mut disk = Disk {
        id: crate::model::DiskId {
            number,
            unique: String::new(),
        },
        model: model_of(&descriptor),
        serial: descriptor.serial.clone(),
        firmware: (!descriptor.revision.is_empty()).then(|| descriptor.revision.clone()),
        removable: descriptor.removable || matches!(bus, Bus::Usb | Bus::Sd),
        bus,
        media: media_of(seek_penalty),
        size: 0,
        sector: 512,
        physical_sector: alignment.map(|(_, physical)| physical).filter(|&p| p > 0),
        style: crate::model::TableStyle::Raw,
        read_only: false,
        offline: false,
        managed: None,
        system_disk: false,
        trim: property(prop::TRIM)
            .and_then(|bytes| parse_flag(&bytes))
            .ok(),
        seek_penalty,
        partitions: Vec::new(),
        free: Vec::new(),
        error: None,
    };
    if let Ok(bytes) = ioctl(&handle, code::DISK_GET_DISK_ATTRIBUTES, &[], 16)
        && let Ok((read_only, offline)) = parse_attributes(&bytes)
    {
        disk.read_only = read_only;
        disk.offline = offline;
    }
    match ioctl(&handle, code::DISK_GET_DRIVE_GEOMETRY_EX, &[], 256)
        .and_then(|b| parse_geometry(&b))
    {
        Ok((size, sector)) => {
            disk.size = size;
            if sector > 0 {
                disk.sector = sector;
            }
        }
        Err(error) => disk.error = Some(format!("Size unreadable: {error}")),
    }
    super::read::fill_layout(&mut disk, super::layout::read(&handle));
    Ok(disk)
}

/// Windows only.
#[cfg(not(windows))]
pub fn read_disk(_number: u32) -> Result<Disk, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}
