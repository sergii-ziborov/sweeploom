//! Partition kinds from GPT type GUIDs and MBR type bytes. Pure, no OS calls.

use crate::model::{ForeignFs, PartKind};

/// GPT type GUIDs this crate knows (lowercase, no braces).
pub mod guid {
    /// EFI system partition.
    pub const EFI: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
    /// Microsoft reserved.
    pub const MSR: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
    /// Basic data (NTFS, FAT, exFAT, ReFS).
    pub const BASIC_DATA: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
    /// Windows recovery environment.
    pub const RECOVERY: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";
    /// Dynamic disk metadata.
    pub const LDM_METADATA: &str = "5808c8aa-7e8f-42e0-85d2-e1e90434cfb3";
    /// Dynamic disk data.
    pub const LDM_DATA: &str = "af9b60a0-1431-4f62-bc68-3311714a69ad";
    /// Storage Spaces.
    pub const STORAGE_SPACES: &str = "e75caf8f-f680-4cee-afa3-b001e56efc2d";
    /// Linux filesystem data.
    pub const LINUX_FS: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
    /// Linux swap.
    pub const LINUX_SWAP: &str = "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f";
    /// Linux LVM.
    pub const LINUX_LVM: &str = "e6d6d379-f507-44c2-a23c-238f2a3df928";
    /// Linux root (x86-64).
    pub const LINUX_ROOT_X64: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";
    /// Apple APFS.
    pub const APFS: &str = "7c3457ef-0000-11aa-aa11-00306543ecac";
    /// Apple HFS+.
    pub const HFS_PLUS: &str = "48465300-0000-11aa-aa11-00306543ecac";
    /// ChromeOS kernel.
    pub const CHROMEOS_KERNEL: &str = "fe3a2a5d-4f32-41a7-b725-accc3285a309";
    /// FreeBSD UFS.
    pub const FREEBSD: &str = "516e7cb4-6ecf-11d6-8ff8-00022d09712b";
}

/// Kind of a GPT partition from its type GUID. Case and braces do not matter.
#[must_use]
pub fn kind_of_gpt(type_guid: &str) -> PartKind {
    let id = type_guid
        .trim()
        .trim_matches(['{', '}'])
        .to_ascii_lowercase();
    match id.as_str() {
        guid::EFI => PartKind::Efi,
        guid::MSR => PartKind::Msr,
        guid::BASIC_DATA => PartKind::Basic,
        guid::RECOVERY => PartKind::Recovery,
        guid::LDM_METADATA => PartKind::LdmMetadata,
        guid::LDM_DATA => PartKind::LdmData,
        guid::STORAGE_SPACES => PartKind::StorageSpaces,
        guid::LINUX_FS | guid::LINUX_ROOT_X64 => PartKind::Foreign(ForeignFs::Linux),
        guid::LINUX_SWAP => PartKind::Foreign(ForeignFs::LinuxSwap),
        guid::LINUX_LVM => PartKind::Foreign(ForeignFs::LinuxLvm),
        guid::APFS | guid::HFS_PLUS => PartKind::Foreign(ForeignFs::Apple),
        guid::CHROMEOS_KERNEL => PartKind::Foreign(ForeignFs::ChromeOs),
        guid::FREEBSD => PartKind::Foreign(ForeignFs::Bsd),
        _ => PartKind::Unknown,
    }
}

/// Kind of an MBR partition from its type byte. `0xee` (GPT protective) is `Unknown`:
/// it never describes a partition the user can act on.
#[must_use]
pub fn kind_of_mbr(byte: u8) -> PartKind {
    match byte {
        0x01 | 0x04 | 0x06 | 0x07 | 0x0b | 0x0c | 0x0e => PartKind::Basic,
        // Windows RE, Compaq/OEM diagnostics, hidden NTFS, Intel Rapid Start, Dell utility.
        0x27 | 0x12 | 0x17 | 0x84 | 0xde => PartKind::Recovery,
        0x05 | 0x0f => PartKind::Extended,
        0x42 => PartKind::LdmData,
        0x82 => PartKind::Foreign(ForeignFs::LinuxSwap),
        0x83 => PartKind::Foreign(ForeignFs::Linux),
        0x8e => PartKind::Foreign(ForeignFs::LinuxLvm),
        0xaf => PartKind::Foreign(ForeignFs::Apple),
        0xef => PartKind::Efi,
        _ => PartKind::Unknown,
    }
}

/// `Partition.type_id` text of an MBR type byte, such as `"mbr:0x07"`.
#[must_use]
pub fn mbr_type_id(byte: u8) -> String {
    format!("mbr:0x{byte:02x}")
}

/// MBR type byte from a `type_id` written by [`mbr_type_id`].
#[must_use]
pub fn mbr_byte(type_id: &str) -> Option<u8> {
    let hex = type_id.strip_prefix("mbr:0x")?;
    u8::from_str_radix(hex, 16).ok()
}

/// GUID text from the 16 bytes Windows stores: the first three fields are
/// little-endian, the last eight bytes are in order.
#[must_use]
pub fn guid_from_le_bytes(bytes: [u8; 16]) -> String {
    let b = bytes;
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15],
    )
}

impl PartKind {
    /// Short name for tooltips and the detail card.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Efi => "EFI system partition",
            Self::Msr => "Microsoft reserved",
            Self::Recovery => "Recovery",
            Self::Basic => "Basic data",
            Self::Extended => "Extended partition",
            Self::LdmMetadata => "Dynamic disk metadata",
            Self::LdmData => "Dynamic disk data",
            Self::StorageSpaces => "Storage Spaces",
            Self::Foreign(ForeignFs::Linux) => "Linux filesystem",
            Self::Foreign(ForeignFs::LinuxSwap) => "Linux swap",
            Self::Foreign(ForeignFs::LinuxLvm) => "Linux LVM",
            Self::Foreign(ForeignFs::Apple) => "Apple filesystem",
            Self::Foreign(ForeignFs::Bsd) => "BSD filesystem",
            Self::Foreign(ForeignFs::ChromeOs) => "ChromeOS",
            Self::Foreign(ForeignFs::Other) => "Other operating system",
            Self::Unknown => "Unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_guid_maps() {
        let table = [
            (guid::EFI, PartKind::Efi),
            (guid::MSR, PartKind::Msr),
            (guid::BASIC_DATA, PartKind::Basic),
            (guid::RECOVERY, PartKind::Recovery),
            (guid::LDM_METADATA, PartKind::LdmMetadata),
            (guid::LDM_DATA, PartKind::LdmData),
            (guid::STORAGE_SPACES, PartKind::StorageSpaces),
            (guid::LINUX_FS, PartKind::Foreign(ForeignFs::Linux)),
            (guid::LINUX_ROOT_X64, PartKind::Foreign(ForeignFs::Linux)),
            (guid::LINUX_SWAP, PartKind::Foreign(ForeignFs::LinuxSwap)),
            (guid::LINUX_LVM, PartKind::Foreign(ForeignFs::LinuxLvm)),
            (guid::APFS, PartKind::Foreign(ForeignFs::Apple)),
            (guid::HFS_PLUS, PartKind::Foreign(ForeignFs::Apple)),
            (
                guid::CHROMEOS_KERNEL,
                PartKind::Foreign(ForeignFs::ChromeOs),
            ),
            (guid::FREEBSD, PartKind::Foreign(ForeignFs::Bsd)),
        ];
        for (text, kind) in table {
            assert_eq!(kind_of_gpt(text), kind, "{text}");
        }
    }

    #[test]
    fn guid_text_ignores_case_and_braces_and_unknown_is_unknown() {
        assert_eq!(
            kind_of_gpt("{C12A7328-F81F-11D2-BA4B-00A0C93EC93B}"),
            PartKind::Efi
        );
        assert_eq!(
            kind_of_gpt("00000000-0000-0000-0000-000000000000"),
            PartKind::Unknown
        );
        assert_eq!(kind_of_gpt(""), PartKind::Unknown);
    }

    #[test]
    fn every_listed_mbr_byte_maps() {
        for byte in [0x07, 0x0b, 0x0c, 0x0e] {
            assert_eq!(kind_of_mbr(byte), PartKind::Basic, "{byte:#x}");
        }
        assert_eq!(kind_of_mbr(0x27), PartKind::Recovery);
        assert_eq!(kind_of_mbr(0x05), PartKind::Extended);
        assert_eq!(kind_of_mbr(0x0f), PartKind::Extended);
        assert_eq!(kind_of_mbr(0x42), PartKind::LdmData);
        assert_eq!(kind_of_mbr(0x82), PartKind::Foreign(ForeignFs::LinuxSwap));
        assert_eq!(kind_of_mbr(0x83), PartKind::Foreign(ForeignFs::Linux));
        assert_eq!(kind_of_mbr(0x8e), PartKind::Foreign(ForeignFs::LinuxLvm));
        assert_eq!(kind_of_mbr(0xaf), PartKind::Foreign(ForeignFs::Apple));
        assert_eq!(kind_of_mbr(0xee), PartKind::Unknown);
        assert_eq!(kind_of_mbr(0xef), PartKind::Efi);
        assert_eq!(kind_of_mbr(0x00), PartKind::Unknown);
    }

    #[test]
    fn mbr_type_ids_round_trip() {
        assert_eq!(mbr_type_id(0x07), "mbr:0x07");
        assert_eq!(mbr_byte("mbr:0x0c"), Some(0x0c));
        assert_eq!(mbr_byte("mbr:zz"), None);
        assert_eq!(mbr_byte(guid::EFI), None);
    }

    #[test]
    fn guid_bytes_are_mixed_endian() {
        // The EFI system partition GUID as Windows stores it.
        let bytes = [
            0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e,
            0xc9, 0x3b,
        ];
        assert_eq!(guid_from_le_bytes(bytes), guid::EFI);
        assert_eq!(kind_of_gpt(&guid_from_le_bytes(bytes)), PartKind::Efi);
    }

    #[test]
    fn labels_are_never_empty() {
        for kind in [
            PartKind::Efi,
            PartKind::Msr,
            PartKind::Recovery,
            PartKind::Basic,
            PartKind::Extended,
            PartKind::LdmMetadata,
            PartKind::LdmData,
            PartKind::StorageSpaces,
            PartKind::Foreign(ForeignFs::Other),
            PartKind::Unknown,
        ] {
            assert!(!kind.label().is_empty());
        }
    }
}
