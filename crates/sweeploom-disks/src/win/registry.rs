//! Registry reads: optimize history, OS TRIM, page files. Owner: D1.
//!
//! The decoders (`SYSTEMTIME`, value kinds, key names) are pure and compile everywhere; only
//! `read_value` calls `RegGetValueW`, and only on `HKEY_LOCAL_MACHINE`.

use crate::model_more::OptimizeStats;
use crate::model_volume::VolumeId;

const REG_DWORD: u32 = 4;
const REG_MULTI_SZ: u32 = 7;
const REG_QWORD: u32 = 11;
const DFRG: &str = r"SOFTWARE\Microsoft\Dfrg\Statistics";
const FILE_SYSTEM: &str = r"SYSTEM\CurrentControlSet\Control\FileSystem";
const MEMORY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

/// A registry value: its type and raw data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    /// `REG_*` type.
    pub kind: u32,
    /// Raw bytes.
    pub data: Vec<u8>,
}

impl Value {
    /// The number of a `REG_DWORD` or `REG_QWORD`.
    #[must_use]
    pub fn number(&self) -> Option<u64> {
        match (self.kind, self.data.len()) {
            (REG_DWORD, 4) => Some(u64::from(u32::from_le_bytes(
                self.data[..4].try_into().ok()?,
            ))),
            (REG_QWORD, 8) => Some(u64::from_le_bytes(self.data[..8].try_into().ok()?)),
            _ => None,
        }
    }

    /// The lines of a `REG_MULTI_SZ`.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        if self.kind != REG_MULTI_SZ {
            return Vec::new();
        }
        let units: Vec<u16> = self
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        super::handle::from_multi_wide(&units)
    }

    /// The text of a `REG_SZ` (or an expanded `REG_EXPAND_SZ`).
    #[must_use]
    pub fn text(&self) -> Option<String> {
        if self.kind != 1 && self.kind != 2 {
            return None;
        }
        let units: Vec<u16> = self
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|&unit| unit != 0)
            .collect();
        Some(String::from_utf16_lossy(&units)).filter(|text| !text.is_empty())
    }
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Decode a 16-byte `SYSTEMTIME` as unix milliseconds, reading its fields as if they were
/// UTC. `None` for an all-zero or impossible time. Callers convert from local time.
#[must_use]
pub fn systemtime_ms(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 16 {
        return None;
    }
    let field = |at: usize| i64::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let (year, month, day) = (field(0), field(2), field(6));
    let (hour, minute, second, ms) = (field(8), field(10), field(12), field(14));
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let total = ((days * 24 + hour) * 60 + minute) * 60 + second;
    u64::try_from(total * 1000 + ms).ok()
}

/// Registry key name of a volume's optimize statistics: `Volume{guid}`.
#[must_use]
pub fn stats_key(id: &VolumeId) -> Option<String> {
    let name = id.0.strip_prefix(r"\\?\")?.trim_end_matches('\\');
    name.starts_with("Volume{").then(|| name.to_owned())
}

/// Optimize statistics from the raw values. A volume that was never optimized has all-zero
/// values; those become `None` so the UI can say "never".
#[must_use]
pub fn build_stats(
    last_run: Option<&[u8]>,
    last_full: Option<&[u8]>,
    percent: Option<u64>,
    fragmented: Option<u64>,
    movable: Option<u64>,
    to_utc: &dyn Fn(u64) -> u64,
) -> OptimizeStats {
    let run = last_run.and_then(systemtime_ms).map(to_utc);
    let full = last_full.and_then(systemtime_ms).map(to_utc);
    OptimizeStats {
        last_run_ms: run,
        last_full_ms: full,
        fragmentation_pct: run.and(percent).map(|p| p.min(100) as u8),
        fragmented_files: run.and(fragmented),
        movable_files: run.and(movable),
    }
}

/// OS-level TRIM from the two value names Windows has used: 0 means on.
#[must_use]
pub fn trim_from(plain: Option<u64>, ntfs: Option<u64>) -> Option<bool> {
    plain.or(ntfs).map(|value| value == 0)
}

#[cfg(windows)]
mod sys {
    use super::Value;
    use crate::win::handle::wide;
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW};

    /// Read `name` under `HKLM\subkey`.
    pub fn read_value(subkey: &str, name: &str) -> Option<Value> {
        let (key, value) = (wide(subkey), wide(name));
        let mut kind = 0_u32;
        let mut size = 0_u32;
        for _ in 0..3 {
            let mut data = vec![0_u8; size as usize];
            let ptr = if data.is_empty() {
                std::ptr::null_mut()
            } else {
                data.as_mut_ptr().cast()
            };
            // SAFETY: the key and value names are NUL-terminated; `data` and `size`
            // describe the buffer; `kind` is a live out slot.
            let status = unsafe {
                RegGetValueW(
                    HKEY_LOCAL_MACHINE,
                    key.as_ptr(),
                    value.as_ptr(),
                    RRF_RT_ANY,
                    &mut kind,
                    ptr,
                    &mut size,
                )
            };
            match status {
                0 if !data.is_empty() || size == 0 => {
                    data.truncate(size as usize);
                    return Some(Value { kind, data });
                }
                0 | 234 => {}
                _ => return None,
            }
        }
        None
    }
}

#[cfg(windows)]
fn read(subkey: &str, name: &str) -> Option<Value> {
    sys::read_value(subkey, name)
}

#[cfg(not(windows))]
fn read(_subkey: &str, _name: &str) -> Option<Value> {
    None
}

/// Local time to UTC, both as unix milliseconds. Identity off Windows or on failure.
#[cfg(windows)]
fn local_to_utc(local_ms: u64) -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::LocalFileTimeToFileTime;
    const EPOCH_DIFF_MS: u64 = 11_644_473_600_000;
    let ticks = (local_ms + EPOCH_DIFF_MS) * 10_000;
    let local = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    // SAFETY: both pointers refer to live `FILETIME` locals.
    if unsafe { LocalFileTimeToFileTime(&local, &mut utc) } == 0 {
        return local_ms;
    }
    let ticks = (u64::from(utc.dwHighDateTime) << 32) | u64::from(utc.dwLowDateTime);
    (ticks / 10_000).saturating_sub(EPOCH_DIFF_MS)
}

#[cfg(not(windows))]
fn local_to_utc(local_ms: u64) -> u64 {
    local_ms
}

/// `HKLM\SOFTWARE\Microsoft\Dfrg\Statistics\Volume{guid}` for `volume`.
#[must_use]
pub fn optimize_stats(volume: &VolumeId) -> Option<OptimizeStats> {
    let key = format!(r"{DFRG}\{}", stats_key(volume)?);
    let run = read(&key, "LastRunTime")?;
    let full = read(&key, "LastRunFullDefragTime");
    let number = |name: &str| read(&key, name).and_then(|value| value.number());
    Some(build_stats(
        Some(&run.data),
        full.as_ref().map(|value| value.data.as_slice()),
        number("LastRunPercentFragmentation"),
        number("FragmentedFiles"),
        number("MovableFiles"),
        &local_to_utc,
    ))
}

/// `DisableDeleteNotification == 0`.
#[must_use]
pub fn trim_enabled_os() -> Option<bool> {
    let number = |name: &str| read(FILE_SYSTEM, name).and_then(|value| value.number());
    trim_from(
        number("DisableDeleteNotification"),
        number("NtfsDisableDeleteNotification"),
    )
}

/// Lines of the `PagingFiles` value of Memory Management.
#[must_use]
pub fn paging_files() -> Vec<String> {
    read(MEMORY, "PagingFiles").map_or_else(Vec::new, |value| value.lines())
}

/// The profile folder of the account `sid` (already checked to be a SID), from
/// `HKLM\...\ProfileList\{sid}\ProfileImagePath`.
#[must_use]
pub fn profile_of(sid: &str) -> Option<String> {
    let key = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}");
    read(&key, "ProfileImagePath").and_then(|value| value.text())
}
