//! Analyze as admin: what the Analyze template prints, folded into an `Analysis`. The
//! template emits one `@@` JSON object per fact (`counters`, `supported`, `bitlocker`);
//! bitmaps and dirty bits are read in Rust by the helper.

use serde_json::Value;

use crate::model::{Disk, DiskId, Extent};
use crate::model_more::{Analysis, Counters};
use crate::model_volume::BitLocker;

/// An empty analysis of `disk` at `fingerprint`.
#[must_use]
pub fn empty(disk: &DiskId, fingerprint: &str) -> Analysis {
    Analysis {
        disk: disk.clone(),
        fingerprint: fingerprint.to_owned(),
        bitmaps: Vec::new(),
        nvme: None,
        counters: None,
        bitlocker: Vec::new(),
        dirty: Vec::new(),
        supported: Vec::new(),
    }
}

fn int(value: &Value, key: &str) -> Option<u64> {
    let field = value.get(key)?;
    field
        .as_u64()
        .or_else(|| field.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
        .or_else(|| field.as_str().and_then(|s| s.trim().parse().ok()))
}

/// `Get-BitLockerVolume`: protection 0 off, 1 on; lock 1 locked.
#[must_use]
pub fn bitlocker_of(protection: Option<u64>, lock: Option<u64>) -> BitLocker {
    match (protection, lock) {
        (_, Some(1)) => BitLocker::Locked,
        (Some(1), _) => BitLocker::On,
        (Some(0), _) => BitLocker::Off,
        _ => BitLocker::Unknown,
    }
}

fn counters(value: &Value) -> Counters {
    let small = |key| int(value, key).and_then(|v| u32::try_from(v).ok());
    Counters {
        temperature_max_c: int(value, "temperature_max").and_then(|v| u16::try_from(v).ok()),
        power_on_hours: int(value, "power_on_hours"),
        wear_pct: int(value, "wear").and_then(|v| u8::try_from(v.min(100)).ok()),
        read_errors_corrected: int(value, "read_corrected"),
        read_errors_uncorrected: int(value, "read_uncorrected"),
        write_errors_corrected: int(value, "write_corrected"),
        write_errors_uncorrected: int(value, "write_uncorrected"),
        start_stop_cycles: small("start_stop"),
        load_unload_cycles: small("load_unload"),
    }
}

/// Fold one `@@` object into `analysis`. Unknown kinds and malformed objects are ignored:
/// the analysis is enrichment, never a reason to fail.
pub fn apply(value: &Value, disk: &Disk, analysis: &mut Analysis) {
    match value.get("kind").and_then(Value::as_str) {
        Some("counters") => analysis.counters = Some(counters(value)),
        Some("supported") => {
            let (Some(offset), Some(size), Some(min), Some(max)) = (
                int(value, "offset"),
                int(value, "size"),
                int(value, "min"),
                int(value, "max"),
            ) else {
                return;
            };
            let extent = Extent::new(offset, size);
            analysis.supported.retain(|(e, _, _)| *e != extent);
            analysis.supported.push((extent, min, max));
        }
        Some("bitlocker") => {
            let letter = value
                .get("letter")
                .and_then(Value::as_str)
                .and_then(|s| s.chars().next())
                .map(|c| c.to_ascii_uppercase());
            let volume = disk
                .partitions
                .iter()
                .filter_map(|p| p.volume.as_ref())
                .find(|v| letter.is_some_and(|l| v.letters.contains(&l)));
            if let Some(volume) = volume {
                let state = bitlocker_of(int(value, "protection"), int(value, "lock"));
                analysis.bitlocker.retain(|(id, _)| id != &volume.id);
                analysis.bitlocker.push((volume.id.clone(), state));
            }
        }
        _ => {}
    }
}

/// The exact bounds of one partition from a `supported` object, as an analysis the
/// safety bounds read.
#[must_use]
pub fn supported_only(disk: &Disk, fingerprint: &str, value: &Value) -> Analysis {
    let mut analysis = empty(&disk.id, fingerprint);
    apply(value, disk, &mut analysis);
    analysis
}
