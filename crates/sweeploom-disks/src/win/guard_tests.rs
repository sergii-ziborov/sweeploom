use super::*;
use crate::fake_data::{disk0, disk1};
use crate::model::ForeignFs;
use crate::model_ops::FsChoice;

fn sector_with(offset: usize, bytes: &[u8]) -> Vec<u8> {
    let mut sector = vec![0u8; 4096];
    sector[offset..offset + bytes.len()].copy_from_slice(bytes);
    sector
}

fn e_drive() -> Partition {
    disk1()
        .partitions
        .into_iter()
        .find(|p| p.volume.as_ref().is_some_and(|v| v.letters == ['E']))
        .expect("E:")
}

#[test]
fn signatures_are_found_at_their_offsets() {
    let cases: [(usize, &[u8], Signature); 9] = [
        (3, b"-FVE-FS-", Signature::BitLocker),
        (0, b"LUKS\xba\xbe", Signature::Luks),
        (32, b"NXSB", Signature::Apfs),
        (1080, &[0x53, 0xEF], Signature::Ext),
        (1024, b"H+", Signature::Hfs),
        (1024, b"HX", Signature::Hfs),
        (3, b"NTFS    ", Signature::Ntfs),
        (3, b"EXFAT   ", Signature::ExFat),
        (82, b"FAT32   ", Signature::Fat32),
    ];
    for (offset, bytes, want) in cases {
        assert_eq!(
            signature(&sector_with(offset, bytes)),
            Some(want),
            "{want:?}"
        );
    }
    assert_eq!(signature(&[0u8; 4096]), None);
    assert_eq!(signature(&[]), None);
    assert_eq!(signature(b"\0\0\0-FVE"), None);
    assert!(Signature::Ext.foreign() && !Signature::Ntfs.foreign());
}

#[test]
fn each_operation_runs_the_guards_of_the_table() {
    let format = |quick| OpKind::Format {
        fs: FsChoice::Ntfs,
        label: String::new(),
        quick,
        unit: None,
    };
    let quick = needs(&format(true));
    assert!(quick.sector && quick.lock && quick.virtual_host && !quick.battery);
    assert!(needs(&format(false)).battery);
    let delete = needs(&OpKind::Delete);
    assert!(delete.sector && delete.lock && delete.virtual_host && !delete.battery);
    let resize = needs(&OpKind::Resize { new_size: 1 });
    assert!(resize.sector && resize.battery && resize.virtual_host && !resize.lock);
    let spot = needs(&OpKind::Repair {
        mode: RepairMode::SpotFix,
    });
    assert_eq!(
        spot,
        Needs {
            lock: true,
            ..Needs::default()
        }
    );
    let defrag = needs(&OpKind::Optimize {
        mode: OptimizeMode::Defrag,
    });
    assert_eq!(
        defrag,
        Needs {
            battery: true,
            ..Needs::default()
        }
    );
    for op in [
        OpKind::Check,
        OpKind::Analyze,
        OpKind::SetLabel { label: "x".into() },
        OpKind::SetLetter { letter: None },
        OpKind::Optimize {
            mode: OptimizeMode::Retrim,
        },
        OpKind::Repair {
            mode: RepairMode::AtRestart,
        },
    ] {
        assert_eq!(needs(&op), Needs::default(), "{op:?}");
    }
}

#[test]
fn bitlocker_and_unexpected_foreign_sectors_refuse() {
    let e = e_drive();
    let block = sector_verdict(&e, Some(Signature::BitLocker)).unwrap_err();
    assert_eq!(block.rule, Rule::BitLockerOn);
    let block = sector_verdict(&e, Some(Signature::Ext)).unwrap_err();
    assert_eq!(block.rule, Rule::ForeignFs);
    assert!(sector_verdict(&e, Some(Signature::Ntfs)).is_ok());
    assert!(sector_verdict(&e, None).is_ok());

    let mut linux = e.clone();
    linux.kind = PartKind::Foreign(ForeignFs::Linux);
    linux.volume = None;
    assert!(sector_verdict(&linux, Some(Signature::Ext)).is_ok());
    let mut raw = e;
    if let Some(volume) = raw.volume.as_mut() {
        volume.fs = FsKind::Raw;
    }
    assert!(sector_verdict(&raw, Some(Signature::Luks)).is_ok());
    assert_eq!(
        sector_verdict(&raw, Some(Signature::BitLocker))
            .unwrap_err()
            .rule,
        Rule::BitLockerOn
    );
}

#[test]
fn battery_below_30_percent_refuses_only_off_the_cable() {
    assert_eq!(
        battery_verdict(true, Some(29)).unwrap_err().rule,
        Rule::OnBattery
    );
    assert!(battery_verdict(true, Some(30)).is_ok());
    assert!(battery_verdict(false, Some(5)).is_ok());
    assert!(battery_verdict(true, None).is_ok());
}

#[test]
fn a_volume_holding_an_attached_vhd_refuses() {
    let e = e_drive();
    let path = e.volume.as_ref().expect("volume").id.0.clone();
    assert!(host_verdict(&e, &[]).is_ok());
    assert!(host_verdict(&e, &["\\\\?\\Volume{other}\\".into()]).is_ok());
    let upper = path.trim_end_matches('\\').to_ascii_uppercase();
    assert_eq!(
        host_verdict(&e, &[upper]).unwrap_err().rule,
        Rule::VirtualHost
    );
    assert_eq!(volume_key("\\\\?\\Volume{AB}"), "\\\\?\\volume{ab}\\");

    let mut vhd = disk1();
    vhd.bus = Bus::Virtual;
    vhd.id.number = 7;
    assert_eq!(virtual_disks(&[disk0(), vhd]), vec![7]);
}
