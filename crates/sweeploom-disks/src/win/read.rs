//! The Windows snapshot. Owner: D1. Frozen signature (Disks P0).
//!
//! `snapshot` reads every disk with access-0 IOCTLs, lists the volumes, and `assemble` (pure)
//! joins them: a volume belongs to the partition that starts where its disk extent starts.
//! BitLocker enrichment is separate (`apply_bitlocker`) because it needs PowerShell.

use std::time::{SystemTime, UNIX_EPOCH};

use super::layout::{self, RawLayout};
use super::volumes::Found;
use crate::DiskError;
use crate::model::{Bus, Disk, DiskId, DiskSnapshot, Managed, Media, PartKind, TableStyle};
use crate::model_volume::{BitLocker, HostFacts, Volume};

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[cfg(test)]
#[path = "tests_join.rs"]
mod tests_join;

/// Unix milliseconds now.
#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Put what the layout query said into `disk`: style, identity, partitions and free gaps. A
/// failure leaves a raw disk with a muted error line, never an error for the whole snapshot.
pub fn fill_layout(disk: &mut Disk, result: Result<RawLayout, DiskError>) {
    let raw_id = format!(
        "raw:{}",
        disk.serial
            .clone()
            .unwrap_or_else(|| format!("disk{}", disk.id.number))
    );
    match result {
        Ok(raw) => {
            disk.id.unique = raw.unique().unwrap_or(raw_id);
            disk.style = raw.style;
            let mut partitions = raw.partitions.clone();
            partitions.sort_by_key(|part| part.extent.offset);
            disk.free = match raw.usable {
                Some(usable) => layout::free_in(usable, &partitions),
                None => layout::free_extents(disk.size, raw.style, &partitions),
            };
            disk.managed = layout::managed_of(&partitions);
            disk.partitions = partitions;
        }
        Err(error) => {
            disk.id.unique = raw_id;
            disk.style = TableStyle::Raw;
            if !matches!(error, DiskError::Unsupported(_)) {
                disk.error = Some(format!("Partition table unreadable: {error}"));
            }
        }
    }
    match disk.bus {
        Bus::Raid => disk.managed = disk.managed.or(Some(Managed::Raid)),
        Bus::Other(ref name) if name == "Storage Spaces" => {
            disk.managed = disk.managed.or(Some(Managed::StorageSpaces));
        }
        _ => {}
    }
}

/// A disk that could not be opened: shown with its error, never hidden.
#[must_use]
pub fn placeholder(number: u32, error: &DiskError) -> Disk {
    Disk {
        id: DiskId {
            number,
            unique: format!("raw:disk{number}"),
        },
        model: format!("Disk {number}"),
        serial: None,
        firmware: None,
        bus: Bus::Other("unknown".to_owned()),
        media: Media::Unknown,
        size: 0,
        sector: 512,
        physical_sector: None,
        style: TableStyle::Raw,
        removable: false,
        read_only: false,
        offline: false,
        managed: None,
        system_disk: false,
        trim: None,
        seek_penalty: None,
        partitions: Vec::new(),
        free: Vec::new(),
        error: Some(format!("The disk could not be read: {error}")),
    }
}

fn set_flags(volume: &mut Volume, kind: PartKind, disk_read_only: bool, host: &HostFacts) {
    let id = &volume.id;
    volume.flags.boot = host.boot_volume.as_ref() == Some(id);
    volume.flags.system |= kind == PartKind::Efi;
    volume.flags.pagefile = host.pagefile_volumes.contains(id);
    volume.flags.app = host.app_volumes.contains(id);
    volume.flags.profile = host.profile_volume.as_ref() == Some(id);
    volume.flags.read_only |= disk_read_only;
}

/// Join disks, volumes and host facts. `hibernation(volume)` says whether the volume holds
/// `hiberfil.sys`. Pure: tests feed fixtures.
#[must_use]
pub fn assemble(
    mut disks: Vec<Disk>,
    found: Vec<Found>,
    host: HostFacts,
    hibernation: &dyn Fn(&Volume) -> bool,
    elevated: bool,
    notes: Vec<String>,
) -> DiskSnapshot {
    for item in found {
        let Found {
            mut volume,
            extents,
        } = item;
        if extents.len() > 1 {
            for (number, _, _) in &extents {
                if let Some(disk) = disks.iter_mut().find(|d| d.id.number == *number) {
                    disk.managed.get_or_insert(Managed::Dynamic);
                }
            }
            continue;
        }
        let Some(&(number, offset, _)) = extents.first() else {
            continue;
        };
        let Some(disk) = disks.iter_mut().find(|d| d.id.number == number) else {
            continue;
        };
        let read_only = disk.read_only;
        let Some(part) = disk
            .partitions
            .iter_mut()
            .find(|p| p.extent.offset == offset)
        else {
            continue;
        };
        set_flags(&mut volume, part.kind, read_only, &host);
        volume.flags.hibernation = volume.flags.boot && hibernation(&volume);
        part.volume = Some(volume);
    }
    for disk in &mut disks {
        disk.system_disk = disk.partitions.iter().any(|part| {
            part.kind == PartKind::Efi || part.volume.as_ref().is_some_and(|v| v.flags.boot)
        });
    }
    DiskSnapshot {
        disks,
        host,
        taken_ms: now_ms(),
        elevated,
        notes,
    }
}

/// Fill in BitLocker state from `values` (drive letter to state) wherever a volume has that letter.
pub fn apply_bitlocker(snapshot: &mut DiskSnapshot, values: &[(char, BitLocker)]) {
    for volume in snapshot
        .disks
        .iter_mut()
        .flat_map(|disk| disk.partitions.iter_mut())
        .filter_map(|part| part.volume.as_mut())
    {
        let known = volume
            .letters
            .iter()
            .find_map(|letter| values.iter().find(|(l, _)| l == letter));
        if let Some((_, state)) = known {
            volume.bitlocker = *state;
        }
    }
}

/// Drive letters of every volume in the snapshot.
#[must_use]
pub fn letters(snapshot: &DiskSnapshot) -> Vec<char> {
    snapshot
        .disks
        .iter()
        .flat_map(|disk| &disk.partitions)
        .filter_map(|part| part.volume.as_ref())
        .flat_map(|volume| volume.letters.iter().copied())
        .collect()
}

#[cfg(windows)]
fn holds_hibernation(volume: &Volume) -> bool {
    volume
        .letters
        .first()
        .is_some_and(|letter| super::host::file_exists(&format!("{letter}:\\hiberfil.sys")))
}

/// Read every disk, partition and volume without admin rights, in under 100 ms.
#[cfg(windows)]
pub fn snapshot() -> Result<DiskSnapshot, DiskError> {
    use super::{device, host, volumes};
    let mut notes = Vec::new();
    let (found, unplaced) = volumes::list_checked().unwrap_or_else(|error| {
        notes.push(format!("Volumes could not be listed: {error}"));
        (Vec::new(), usize::MAX)
    });
    if unplaced > 0 && unplaced != usize::MAX {
        notes.push(format!(
            "{unplaced} volume(s) could not be read; their partitions are left alone."
        ));
    }
    let mut host_facts = host::facts_with(&found);
    host_facts.volumes_incomplete = unplaced > 0;
    let (mut disks, mut missing) = (Vec::new(), 0_u32);
    for number in 0..64 {
        match device::read_disk(number) {
            Ok(disk) => {
                missing = 0;
                disks.push(disk);
            }
            Err(DiskError::NotFound) => {
                missing += 1;
                if missing >= 8 {
                    break;
                }
            }
            Err(error) => {
                missing = 0;
                notes.push(format!("Disk {number}: {error}"));
                disks.push(placeholder(number, &error));
            }
        }
    }
    if disks.is_empty() {
        notes.push("No disks could be read.".to_owned());
    }
    Ok(assemble(
        disks,
        found,
        host_facts,
        &holds_hibernation,
        host::is_elevated(),
        notes,
    ))
}

/// Windows only.
#[cfg(not(windows))]
pub fn snapshot() -> Result<DiskSnapshot, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}
