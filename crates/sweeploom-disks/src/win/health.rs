//! Temperature and NVMe health log without admin. Owner: D1.
//!
//! Section 5.2. The parsers and the status rules are pure and compile everywhere; `read` asks
//! the disk with access-0 storage property queries and the registry for optimize history.

use super::handle::{u8_at, u16_at, u32_at, u128_at};
use crate::DiskError;
use crate::model::DiskId;
use crate::model_more::{Counters, DiskHealth, HealthStatus, NvmeHealth};

#[cfg(test)]
#[path = "tests_more.rs"]
mod tests_more;

/// What `StorageDeviceTemperatureProperty` said, in degrees Celsius.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Temperature {
    /// First sensor.
    pub current: Option<i16>,
    /// Warning threshold.
    pub warning: Option<i16>,
    /// Critical threshold.
    pub critical: Option<i16>,
}

/// A plausible Celsius reading: drives report 0 or 0x7fff when they have no value.
fn plausible(value: i16) -> Option<i16> {
    (value > -40 && value < 200).then_some(value)
}

/// Parse `STORAGE_TEMPERATURE_DATA_DESCRIPTOR`: thresholds at 8 and 10, the count at 12,
/// 16-byte entries from byte 24 with the temperature 2 bytes into each.
pub fn parse_temperature(bytes: &[u8]) -> Result<Temperature, DiskError> {
    let critical = u16_at(bytes, 8)? as i16;
    let warning = u16_at(bytes, 10)? as i16;
    let count = u16_at(bytes, 12)?;
    let current = if count > 0 {
        plausible(u16_at(bytes, 24 + 2)? as i16)
    } else {
        None
    };
    Ok(Temperature {
        current,
        warning: plausible(warning).filter(|&w| w > 0),
        critical: plausible(critical).filter(|&c| c > 0),
    })
}

/// The `STORAGE_PROPERTY_QUERY` for the NVMe health log page: property 50, protocol type 3
/// (NVMe), data type 2 (log page), log 2, 512 bytes after a 40-byte header.
#[must_use]
pub fn nvme_query() -> Vec<u8> {
    let words: [u32; 12] = [50, 0, 3, 2, 2, 0, 40, 512, 0, 0, 0, 0];
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// Parse the 512-byte NVMe SMART / health log (log page 2).
pub fn parse_nvme_log(log: &[u8]) -> Result<NvmeHealth, DiskError> {
    Ok(NvmeHealth {
        critical_warning: u8_at(log, 0)?,
        temperature_k: u16_at(log, 1)?,
        spare_pct: u8_at(log, 3)?,
        spare_threshold_pct: u8_at(log, 4)?,
        used_pct: u8_at(log, 5)?,
        data_read_units: u128_at(log, 32)?,
        data_written_units: u128_at(log, 48)?,
        power_cycles: u128_at(log, 112)?,
        power_on_hours: u128_at(log, 128)?,
        unsafe_shutdowns: u128_at(log, 144)?,
        media_errors: u128_at(log, 160)?,
        error_log_entries: u128_at(log, 176)?,
    })
}

/// Find the log inside the property reply: 8 bytes of descriptor header, then the protocol
/// data, whose own offset field says where the log starts.
pub fn nvme_log_from_reply(reply: &[u8]) -> Result<NvmeHealth, DiskError> {
    let start = 8 + u32_at(reply, 24)? as usize;
    let log = reply
        .get(start..start + 512)
        .ok_or_else(|| DiskError::Parse("The NVMe health log is cut short.".to_owned()))?;
    parse_nvme_log(log)
}

const CRITICAL_BITS: [&str; 6] = [
    "The spare capacity is below the drive's threshold.",
    "The temperature is outside the safe range.",
    "The drive reports degraded reliability.",
    "The drive has switched to read-only.",
    "The drive's volatile memory backup failed.",
    "The persistent memory region is read-only.",
];

/// Overall status and the reasons for it (section 3.6). `Unknown` when nothing was readable.
#[must_use]
pub fn assess(
    nvme: Option<&NvmeHealth>,
    temperature: Option<i16>,
    warning: Option<i16>,
    counters: Option<&Counters>,
) -> (HealthStatus, Vec<String>) {
    if nvme.is_none() && temperature.is_none() && counters.is_none() {
        return (HealthStatus::Unknown, Vec::new());
    }
    let (mut failing, mut warn) = (Vec::new(), Vec::new());
    if let Some(nvme) = nvme {
        for (bit, text) in CRITICAL_BITS.iter().enumerate() {
            if nvme.critical_warning & (1 << bit) != 0 {
                failing.push((*text).to_owned());
            }
        }
        if nvme.spare_pct < nvme.spare_threshold_pct && nvme.critical_warning & 1 == 0 {
            failing.push(CRITICAL_BITS[0].to_owned());
        }
        if nvme.used_pct >= 90 {
            warn.push(format!("{} % of the rated writes are used.", nvme.used_pct));
        }
        if nvme.media_errors > 0 {
            warn.push(format!("{} media errors were logged.", nvme.media_errors));
        }
    }
    if let (Some(now), Some(limit)) = (temperature, warning)
        && now >= limit
    {
        warn.push(format!(
            "{now} °C is at or above the {limit} °C warning level."
        ));
    }
    if let Some(counters) = counters {
        let bad = counters.read_errors_uncorrected.unwrap_or(0)
            + counters.write_errors_uncorrected.unwrap_or(0);
        if bad > 0 {
            warn.push(format!("{bad} errors could not be corrected."));
        }
    }
    if !failing.is_empty() {
        failing.extend(warn);
        (HealthStatus::Failing, failing)
    } else if !warn.is_empty() {
        (HealthStatus::Warning, warn)
    } else {
        (HealthStatus::Healthy, Vec::new())
    }
}

/// Assemble a `DiskHealth` from what was read. Pure.
#[must_use]
pub fn compose(
    disk: &DiskId,
    temperature: Option<Temperature>,
    nvme: Option<NvmeHealth>,
    optimize: Vec<(crate::VolumeId, crate::OptimizeStats)>,
    trim_enabled_os: Option<bool>,
) -> DiskHealth {
    let from_log = nvme
        .as_ref()
        .filter(|log| log.temperature_k > 0)
        .and_then(|log| i16::try_from(i32::from(log.temperature_k) - 273).ok())
        .and_then(plausible);
    let now = temperature.and_then(|t| t.current).or(from_log);
    let warn = temperature.and_then(|t| t.warning);
    let (status, reasons) = assess(nvme.as_ref(), now, warn, None);
    DiskHealth {
        disk: disk.clone(),
        status,
        reasons,
        temperature_c: now,
        temperature_warn_c: warn,
        temperature_crit_c: temperature.and_then(|t| t.critical),
        nvme,
        counters: None,
        optimize,
        trim_enabled_os,
    }
}

/// Health of one disk from the storage property queries of section 5.2.
#[cfg(windows)]
pub fn read(disk: &DiskId) -> Result<DiskHealth, DiskError> {
    use super::device::{path_of, prop, query};
    use super::handle::{Handle, code, ioctl};
    let handle = Handle::open_query(&path_of(disk.number))?;
    let ask = |input: &[u8], size: usize| ioctl(&handle, code::STORAGE_QUERY_PROPERTY, input, size);
    let temperature = ask(&query(prop::TEMPERATURE), 128)
        .and_then(|bytes| parse_temperature(&bytes))
        .ok();
    let mut nvme = ask(&nvme_query(), 560)
        .and_then(|bytes| nvme_log_from_reply(&bytes))
        .ok();
    if nvme.is_none() {
        let model = ask(&query(prop::DEVICE), 512)
            .and_then(|bytes| super::device::parse_descriptor(&bytes))
            .map(|descriptor| super::device::model_of(&descriptor))
            .unwrap_or_default();
        if super::realtek::supports_model(&model) {
            use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            let pass_through = Handle::open_with(
                &path_of(disk.number),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                0,
            );
            nvme = pass_through
                .and_then(|handle| super::realtek::read_health(&handle))
                .ok();
        }
    }
    let optimize = super::volumes::list_with_extents()
        .unwrap_or_default()
        .into_iter()
        .filter(|found| {
            found
                .extents
                .iter()
                .any(|(number, _, _)| *number == disk.number)
        })
        .filter_map(|found| {
            super::registry::optimize_stats(&found.volume.id).map(|stats| (found.volume.id, stats))
        })
        .collect();
    Ok(compose(
        disk,
        temperature,
        nvme,
        optimize,
        super::registry::trim_enabled_os(),
    ))
}

/// Windows only.
#[cfg(not(windows))]
pub fn read(_disk: &DiskId) -> Result<DiskHealth, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}
