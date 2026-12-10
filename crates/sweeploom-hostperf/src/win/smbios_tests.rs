use super::*;

/// A type 16 array: system memory, ECC code `ecc`, `slots` devices.
fn array(ecc: u8, slots: u16) -> Vec<u8> {
    let mut bytes = vec![0_u8; 0x17];
    bytes[0] = 16;
    bytes[1] = 0x17;
    bytes[0x05] = 3;
    bytes[0x06] = ecc;
    bytes[0x0D..0x0F].copy_from_slice(&slots.to_le_bytes());
    bytes.extend([0, 0]);
    bytes
}

/// A type 17 device of `size_mb` (0: empty slot) with locator, maker and part strings.
fn device(size_mb: u16, kind: u8, form: u8, speed: u16, strings: &[&str]) -> Vec<u8> {
    let mut bytes = vec![0_u8; 0x28];
    bytes[0] = 17;
    bytes[1] = 0x28;
    bytes[0x0C..0x0E].copy_from_slice(&size_mb.to_le_bytes());
    bytes[0x0E] = form;
    bytes[0x10] = 1;
    bytes[0x12] = kind;
    bytes[0x15..0x17].copy_from_slice(&speed.to_le_bytes());
    bytes[0x17] = 2;
    bytes[0x1A] = 3;
    bytes[0x20..0x22].copy_from_slice(&(speed - 800).to_le_bytes());
    for text in strings {
        bytes.extend(text.as_bytes());
        bytes.push(0);
    }
    if strings.is_empty() {
        bytes.push(0);
    }
    bytes.push(0);
    bytes
}

fn table() -> Vec<u8> {
    let mut all = array(3, 2);
    all.extend(device(
        16_384,
        0x22,
        0x0D,
        5600,
        &["DIMM A1", "Example", "EX16G"],
    ));
    all.extend(device(
        0,
        0x22,
        0x0D,
        5600,
        &["DIMM B1", "Unknown", "NO DIMM"],
    ));
    all.extend(device(
        16_384,
        0x22,
        0x0D,
        5600,
        &["DIMM B2", "Example", "EX16G"],
    ));
    all.extend([127, 4, 0, 0, 0, 0]);
    all
}

#[test]
fn slots_modules_kind_form_and_speed_come_out_of_the_table() {
    let info = parse(&table());
    assert_eq!(info.slots_total, Some(2));
    assert_eq!(info.slots_used, Some(2), "the empty slot is not a module");
    assert_eq!(info.installed, Some(32 << 30));
    assert_eq!(info.kind.as_deref(), Some("DDR5"));
    assert_eq!(info.form.as_deref(), Some("SODIMM"));
    assert_eq!(info.ecc, Some(false));
    assert_eq!(info.speed_mts(), Some(5600));
    assert_eq!(info.configured_mts(), Some(4800));
    let first = &info.modules[0];
    assert_eq!(first.locator, "DIMM A1");
    assert_eq!(first.manufacturer.as_deref(), Some("Example"));
    assert_eq!(first.part.as_deref(), Some("EX16G"));
}

#[test]
fn placeholders_extended_sizes_and_garbage_are_handled() {
    let mut big = device(0x7FFF, 0x1A, 0x09, 3200, &[]);
    big[0x1C..0x20].copy_from_slice(&65_536_u32.to_le_bytes());
    let info = parse(&big);
    assert_eq!(info.installed, Some(64 << 30));
    assert_eq!(info.modules[0].locator, "Slot");
    assert_eq!(info.modules[0].manufacturer, None);
    assert_eq!(info.kind.as_deref(), Some("DDR4"));
    assert_eq!(info.form.as_deref(), Some("DIMM"));
    assert_eq!(parse(&[]), RamInfo::default());
    assert_eq!(
        parse(&[17, 200, 0]),
        RamInfo::default(),
        "a length past the end stops"
    );
    assert_eq!(parse(&array(6, 4)).ecc, Some(true));
    assert_eq!(memory_type(0x23), Some("LPDDR5"));
    assert_eq!(memory_type(0x99), None);
    assert_eq!(form_factor(0x0B), Some("Row of chips"));
}
