//! The memory part of the SMBIOS table: slots, modules, type, form and speed. Pure parser; the
//! table itself comes from `GetSystemFirmwareTable('RSMB')`, which needs no admin rights.

use crate::{RamInfo, RamModule};

/// One structure of the table: type, formatted bytes (header included) and its strings.
struct Structure<'a> {
    kind: u8,
    bytes: &'a [u8],
    strings: Vec<&'a [u8]>,
}

impl Structure<'_> {
    fn u8_at(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    fn u16_at(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes([
            *self.bytes.get(at)?,
            *self.bytes.get(at + 1)?,
        ]))
    }

    fn u32_at(&self, at: usize) -> Option<u32> {
        let b = self.bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// The string a formatted byte points to (1-based), trimmed; `None` when empty or unset.
    fn text(&self, at: usize) -> Option<String> {
        let index = usize::from(self.u8_at(at)?);
        let raw = self.strings.get(index.checked_sub(1)?)?;
        let text = String::from_utf8_lossy(raw).trim().to_owned();
        (!text.is_empty() && !is_placeholder(&text)).then_some(text)
    }
}

fn is_placeholder(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "unknown",
        "not specified",
        "to be filled",
        "none",
        "undefined",
    ]
    .iter()
    .any(|word| lower.starts_with(word))
        || text.chars().all(|c| c == '0' || c == ' ')
}

/// Walk the structures of a raw table (without the 8-byte `RawSMBIOSData` header).
fn structures(table: &[u8]) -> Vec<Structure<'_>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= table.len() {
        let kind = table[at];
        let len = usize::from(table[at + 1]);
        if len < 4 || at + len > table.len() {
            break;
        }
        let bytes = &table[at..at + len];
        let mut cursor = at + len;
        let mut strings = Vec::new();
        // Strings follow, each NUL-terminated; a double NUL ends the set.
        while let Some(rest) = table.get(cursor..) {
            let end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
            if end == 0 {
                cursor += 1;
                if strings.is_empty() {
                    cursor += 1;
                }
                break;
            }
            strings.push(&rest[..end]);
            cursor += end + 1;
        }
        out.push(Structure {
            kind,
            bytes,
            strings,
        });
        if kind == 127 {
            break;
        }
        at = cursor;
    }
    out
}

/// "DDR5", "LPDDR4" and the like from SMBIOS memory type codes.
#[must_use]
pub fn memory_type(code: u8) -> Option<&'static str> {
    Some(match code {
        0x12 => "DDR",
        0x13 => "DDR2",
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x20 => "HBM",
        0x21 => "HBM2",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x24 => "HBM3",
        _ => return None,
    })
}

/// "DIMM", "SODIMM" and the like from SMBIOS form factor codes.
#[must_use]
pub fn form_factor(code: u8) -> Option<&'static str> {
    Some(match code {
        0x09 => "DIMM",
        0x0B => "Row of chips",
        0x0D => "SODIMM",
        0x0E => "SRIMM",
        0x0F => "FB-DIMM",
        0x10 => "Die",
        0x11 => "CAMM",
        _ => return None,
    })
}

/// Size of a type 17 module in bytes; `None` for an empty slot or an unknown size.
fn module_size(device: &Structure<'_>) -> Option<u64> {
    const MIB: u64 = 1 << 20;
    match device.u16_at(0x0C)? {
        0 | 0xFFFF => None,
        0x7FFF => Some(u64::from(device.u32_at(0x1C)? & 0x7FFF_FFFF) * MIB),
        raw if raw & 0x8000 != 0 => Some(u64::from(raw & 0x7FFF) * 1024),
        raw => Some(u64::from(raw) * MIB),
    }
}

fn speed(device: &Structure<'_>, at: usize, extended: usize) -> Option<u32> {
    match device.u16_at(at)? {
        0 => None,
        0xFFFF => device.u32_at(extended).filter(|v| *v > 0),
        mts => Some(u32::from(mts)),
    }
}

fn module(device: &Structure<'_>) -> Option<(RamModule, Option<u8>, Option<u8>)> {
    let size = module_size(device)?;
    let module = RamModule {
        locator: device
            .text(0x10)
            .or_else(|| device.text(0x11))
            .unwrap_or_else(|| "Slot".to_owned()),
        size,
        speed_mts: speed(device, 0x15, 0x54),
        configured_mts: speed(device, 0x20, 0x58),
        manufacturer: device.text(0x17),
        part: device.text(0x1A),
    };
    Some((module, device.u8_at(0x12), device.u8_at(0x0E)))
}

/// Parse the table data that follows the 8-byte `RawSMBIOSData` header.
#[must_use]
pub fn parse(table: &[u8]) -> RamInfo {
    let mut info = RamInfo::default();
    let mut slots = 0_u32;
    let mut ecc = None;
    let mut kinds = Vec::new();
    let mut forms = Vec::new();
    for item in structures(table) {
        match item.kind {
            // Physical memory array used as system memory.
            16 if item.u8_at(0x05) == Some(3) => {
                slots += u32::from(item.u16_at(0x0D).unwrap_or(0));
                ecc = item
                    .u8_at(0x06)
                    .map(|code| code >= 4 && code != 0xFF)
                    .or(ecc);
            }
            17 => {
                if let Some((module, kind, form)) = module(&item) {
                    kinds.extend(kind.and_then(memory_type));
                    forms.extend(form.and_then(form_factor));
                    info.modules.push(module);
                }
            }
            _ => {}
        }
    }
    info.slots_total = (slots > 0).then_some(slots);
    info.slots_used = u32::try_from(info.modules.len()).ok().filter(|n| *n > 0);
    info.installed = Some(info.modules.iter().map(|m| m.size).sum::<u64>()).filter(|b| *b > 0);
    info.kind = kinds.first().map(|k| (*k).to_owned());
    info.form = forms.first().map(|f| (*f).to_owned());
    info.ecc = ecc;
    info
}

#[cfg(test)]
#[path = "smbios_tests.rs"]
mod tests;
