//! Guards inside the helper: boot sector signature, lock test, battery, virtual disk host.
//! Owner: D2.
//!
//! Which guard applies to which operation, and what a boot sector says, are pure and
//! tested everywhere. The reads (a 4 KiB `GENERIC_READ` of `\\.\PhysicalDriveN`, a lock
//! and unlock of the volume, the power status, the VHD host query) run only inside the
//! elevated helper, right before the template.

use crate::model::{Bus, Disk, PartKind, Partition};
use crate::model_ops::{Block, OpKind, OptimizeMode, RepairMode, Rule};
use crate::model_volume::FsKind;
use crate::safety::name_of;

/// What a boot sector or superblock says it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signature {
    /// BitLocker (`-FVE-FS-`).
    BitLocker,
    /// NTFS.
    Ntfs,
    /// exFAT.
    ExFat,
    /// FAT32.
    Fat32,
    /// ext2, ext3 or ext4.
    Ext,
    /// LUKS.
    Luks,
    /// APFS.
    Apfs,
    /// HFS+ or HFSX.
    Hfs,
}

impl Signature {
    /// A file system Windows does not read.
    #[must_use]
    pub const fn foreign(self) -> bool {
        matches!(self, Self::Ext | Self::Luks | Self::Apfs | Self::Hfs)
    }
}

fn at(bytes: &[u8], offset: usize, want: &[u8]) -> bool {
    bytes.get(offset..offset + want.len()) == Some(want)
}

/// The signature in the first 4 KiB of a partition, if any.
#[must_use]
pub fn signature(bytes: &[u8]) -> Option<Signature> {
    if at(bytes, 3, b"-FVE-FS-") {
        Some(Signature::BitLocker)
    } else if at(bytes, 0, b"LUKS\xba\xbe") {
        Some(Signature::Luks)
    } else if at(bytes, 32, b"NXSB") {
        Some(Signature::Apfs)
    } else if at(bytes, 1080, &[0x53, 0xEF]) {
        Some(Signature::Ext)
    } else if at(bytes, 1024, b"H+") || at(bytes, 1024, b"HX") {
        Some(Signature::Hfs)
    } else if at(bytes, 3, b"NTFS    ") {
        Some(Signature::Ntfs)
    } else if at(bytes, 3, b"EXFAT   ") {
        Some(Signature::ExFat)
    } else if at(bytes, 82, b"FAT32   ") {
        Some(Signature::Fat32)
    } else {
        None
    }
}

/// The guards of section 6.3 an operation needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// Read the boot sector for BitLocker and foreign signatures.
    pub sector: bool,
    /// Lock and unlock the volume once.
    pub lock: bool,
    /// Refuse on battery below 30 %.
    pub battery: bool,
    /// Refuse when the volume hosts an attached virtual disk.
    pub virtual_host: bool,
}

/// Which guards `op` needs.
#[must_use]
pub const fn needs(op: &OpKind) -> Needs {
    let none = Needs {
        sector: false,
        lock: false,
        battery: false,
        virtual_host: false,
    };
    match op {
        OpKind::Format { quick, .. } => Needs {
            sector: true,
            lock: true,
            battery: !*quick,
            virtual_host: true,
        },
        OpKind::Delete => Needs {
            sector: true,
            lock: true,
            battery: false,
            virtual_host: true,
        },
        OpKind::Resize { .. } => Needs {
            sector: true,
            lock: false,
            battery: true,
            virtual_host: true,
        },
        OpKind::Repair {
            mode: RepairMode::SpotFix,
        } => Needs { lock: true, ..none },
        OpKind::Optimize {
            mode: OptimizeMode::Defrag,
        } => Needs {
            battery: true,
            ..none
        },
        _ => none,
    }
}

/// What the boot sector of `part` allows. BitLocker always refuses; a foreign file system
/// refuses unless the snapshot already showed the partition as foreign or without a
/// readable file system (then the token was the `DISK n PART m` form).
pub fn sector_verdict(part: &Partition, found: Option<Signature>) -> Result<(), Block> {
    let name = name_of(part);
    match found {
        Some(Signature::BitLocker) => Err(Block {
            rule: Rule::BitLockerOn,
            text: format!("{name} is encrypted with BitLocker. Turn BitLocker off first."),
        }),
        Some(sig) if sig.foreign() => {
            let unreadable =
                |fs: FsKind| matches!(fs, FsKind::Raw | FsKind::Other | FsKind::Unreadable);
            let known = matches!(part.kind, PartKind::Foreign(_) | PartKind::Unknown)
                || part.volume.as_ref().is_none_or(|v| unreadable(v.fs));
            if known {
                Ok(())
            } else {
                Err(Block {
                    rule: Rule::ForeignFs,
                    text: format!(
                        "{name} holds a file system from another system. Nothing was changed."
                    ),
                })
            }
        }
        _ => Ok(()),
    }
}

/// The battery verdict: on battery below 30 % refuses.
pub fn battery_verdict(on_battery: bool, percent: Option<u8>) -> Result<(), Block> {
    match percent {
        Some(p) if on_battery && p < 30 => Err(Block {
            rule: Rule::OnBattery,
            text: format!("Plug in the power cable first. The battery is at {p} %."),
        }),
        _ => Ok(()),
    }
}

/// Normalize a volume path for comparison: lowercase, one trailing backslash.
#[must_use]
pub fn volume_key(path: &str) -> String {
    let mut key = path.trim().trim_end_matches('\\').to_ascii_lowercase();
    key.push('\\');
    key
}

/// The virtual-host verdict: `hosts` are the host volumes of the attached virtual disks.
pub fn host_verdict(part: &Partition, hosts: &[String]) -> Result<(), Block> {
    let Some(volume) = part.volume.as_ref() else {
        return Ok(());
    };
    let key = volume_key(&volume.id.0);
    if hosts.iter().any(|h| volume_key(h) == key) {
        Err(Block {
            rule: Rule::VirtualHost,
            text: format!(
                "{} holds an attached virtual disk. Detach it first.",
                name_of(part)
            ),
        })
    } else {
        Ok(())
    }
}

/// Attached virtual disks among `disks`.
#[must_use]
pub fn virtual_disks(disks: &[Disk]) -> Vec<u32> {
    disks
        .iter()
        .filter(|d| d.bus == Bus::Virtual)
        .map(|d| d.id.number)
        .collect()
}

/// Run every guard `op` needs on `part` of `disk`. `disks` is the whole snapshot, for the
/// virtual-host check.
pub fn check(
    op: &OpKind,
    disk: &Disk,
    part: Option<&Partition>,
    disks: &[Disk],
) -> Result<(), Block> {
    let need = needs(op);
    if need.battery {
        let (on_battery, percent) = sys::battery();
        battery_verdict(on_battery, percent)?;
    }
    let Some(part) = part else {
        return Ok(());
    };
    if need.sector {
        let Some(bytes) = sys::read_sector(disk.id.number, part.extent.offset) else {
            return Err(unread_sector());
        };
        sector_verdict(part, signature(&bytes))?;
    }
    if need.virtual_host {
        let Some(hosts) = sys::host_volumes(&virtual_disks(disks)) else {
            return Err(Block {
                rule: Rule::VirtualHost,
                text: format!(
                    "Could not check whether a virtual disk is stored on {}; nothing was done.",
                    name_of(part)
                ),
            });
        };
        host_verdict(part, &hosts)?;
    }
    if need.lock && !lock_ok(disk, part) {
        let shown = part
            .volume
            .as_ref()
            .and_then(|v| v.letters.first())
            .map_or_else(|| name_of(part), |l| format!("{l}:"));
        return Err(Block {
            rule: Rule::InUse,
            text: format!("Close programs using {shown}, then try again."),
        });
    }
    Ok(())
}

/// The refusal when the start of the partition could not be read: BitLocker cannot be
/// ruled out, so nothing runs.
#[must_use]
pub fn unread_sector() -> Block {
    Block {
        rule: Rule::BitLockerOn,
        text: "Could not read the start of the partition to check for BitLocker; nothing was done."
            .to_owned(),
    }
}

/// The lock test on the volume, or, for a Basic partition whose volume the snapshot did
/// not join, on the partition device itself (it opens the same volume).
fn lock_ok(disk: &Disk, part: &Partition) -> bool {
    match (&part.volume, part.kind) {
        (Some(volume), _) => sys::lock_test(&volume.id.0),
        (None, PartKind::Basic) => sys::lock_test(&partition_path(disk.id.number, part.number)),
        (None, _) => true,
    }
}

/// `\\?\GLOBALROOT\Device\HarddiskN\PartitionM`.
#[must_use]
pub fn partition_path(disk: u32, number: u32) -> String {
    format!(r"\\?\GLOBALROOT\Device\Harddisk{disk}\Partition{number}")
}

#[cfg(windows)]
#[path = "guard_sys.rs"]
mod sys;

#[cfg(not(windows))]
mod sys {
    pub(super) const fn battery() -> (bool, Option<u8>) {
        (false, None)
    }
    pub(super) const fn read_sector(_disk: u32, _offset: u64) -> Option<Vec<u8>> {
        None
    }
    pub(super) const fn host_volumes(_disks: &[u32]) -> Option<Vec<String>> {
        Some(Vec::new())
    }
    pub(super) const fn lock_test(_volume: &str) -> bool {
        true
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
