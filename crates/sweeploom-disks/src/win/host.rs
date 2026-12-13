//! Host facts: boot volume, app volume, profile, page files, battery, elevation. Owner: D1.
//! Frozen signature `is_elevated` (Disks P0).
//!
//! `parse_paging_files` and `battery_of` are pure; the rest asks Windows.

use crate::DiskError;
use crate::model_volume::{Battery, HostFacts, VolumeId};

/// One line of the `PagingFiles` registry value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagingEntry {
    /// A page file on this drive letter.
    Drive(char),
    /// `?:\pagefile.sys`: the system manages page files on every volume.
    Any,
}

/// Parse the lines of `PagingFiles`: the first token of each, `C:\pagefile.sys 0 0` style.
#[must_use]
pub fn parse_paging_files(lines: &[String]) -> Vec<PagingEntry> {
    lines
        .iter()
        .filter_map(|line| {
            let token = line.split_whitespace().next()?;
            let token = token.strip_prefix(r"\??\").unwrap_or(token);
            let mut chars = token.chars();
            let first = chars.next()?;
            if chars.next() != Some(':') {
                return None;
            }
            match first {
                '?' => Some(PagingEntry::Any),
                c if c.is_ascii_alphabetic() => Some(PagingEntry::Drive(c.to_ascii_uppercase())),
                _ => None,
            }
        })
        .collect()
}

/// Battery from the fields of `SYSTEM_POWER_STATUS`: `None` on a desktop or when unknown.
#[must_use]
pub fn battery_of(ac_line: u8, battery_flag: u8, percent: u8) -> Option<Battery> {
    if battery_flag == 128 || battery_flag == 255 {
        return None;
    }
    let on_battery = ac_line == 0;
    let percent = match percent {
        0..=100 => percent,
        _ if on_battery => 0,
        _ => 100,
    };
    Some(Battery {
        on_battery,
        percent,
    })
}

/// This process runs elevated (`TokenElevation`).
#[cfg(windows)]
#[must_use]
pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the pseudo handle of the current process needs no closing; `token` is a
    // writable out slot.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned = 0_u32;
    // SAFETY: `token` is a live query token; the out buffer is a `TOKEN_ELEVATION` and its
    // exact size is passed.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            std::ptr::from_mut(&mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    // SAFETY: `token` was opened above and is closed once.
    unsafe { CloseHandle(token) };
    ok != 0 && elevation.TokenIsElevated != 0
}

/// Elevation is a Windows idea.
#[cfg(not(windows))]
#[must_use]
pub fn is_elevated() -> bool {
    false
}

/// Facts the safety rules need.
#[cfg(windows)]
pub fn facts() -> Result<HostFacts, DiskError> {
    let found = super::volumes::list_with_extents()?;
    Ok(facts_with(&found))
}

/// Windows only.
#[cfg(not(windows))]
pub fn facts() -> Result<HostFacts, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}

/// Facts from an already enumerated volume list, so a snapshot enumerates once.
#[cfg(windows)]
#[must_use]
pub fn facts_with(found: &[super::volumes::Found]) -> HostFacts {
    use super::registry;
    use super::volumes::sys::{name_of_root, volume_of};
    let system = system_directory();
    let exe = std::env::current_exe().ok();
    let app_data = ["SWEEPLOOM_APP_DATA", "LOCALAPPDATA", "APPDATA"]
        .into_iter()
        .find_map(std::env::var_os);
    let mut app_volumes: Vec<_> = [exe.map(std::path::PathBuf::into_os_string), app_data]
        .into_iter()
        .flatten()
        .filter_map(|path| volume_of(&path.to_string_lossy()))
        .collect();
    app_volumes.dedup();
    let mut pagefile_volumes = Vec::new();
    for entry in parse_paging_files(&registry::paging_files()) {
        match entry {
            PagingEntry::Drive(letter) => {
                pagefile_volumes.extend(name_of_root(&format!("{letter}:\\")));
            }
            PagingEntry::Any => {
                for letter in found.iter().flat_map(|f| f.volume.letters.iter()) {
                    if file_exists(&format!("{letter}:\\pagefile.sys")) {
                        pagefile_volumes.extend(name_of_root(&format!("{letter}:\\")));
                    }
                }
            }
        }
    }
    pagefile_volumes.sort_by(|a, b| a.0.cmp(&b.0));
    pagefile_volumes.dedup();
    HostFacts {
        boot_volume: system.and_then(|dir| volume_of(&dir)),
        app_volumes,
        profile_volume: std::env::var("USERPROFILE")
            .ok()
            .and_then(|path| volume_of(&path)),
        pagefile_volumes,
        battery: battery(),
        platform: crate::model_volume::Platform::Windows,
        volumes_incomplete: false,
    }
}

/// Make the profile and app rules protect the account that asked for the operation, not
/// only the account the elevated helper runs as (an administrator who approved the prompt).
/// The client's profile volume becomes the profile volume; the helper's own profile volume
/// and the client's `AppData\Local` volume join the app volumes. Pure.
pub fn apply_client(host: &mut HostFacts, profile: VolumeId, local: Option<VolumeId>) {
    let own = host.profile_volume.replace(profile);
    for volume in own.into_iter().chain(local) {
        if !host.app_volumes.contains(&volume) {
            host.app_volumes.push(volume);
        }
    }
}

/// `apply_client` for the account `sid` (already checked to be a SID). `false` when its
/// profile folder cannot be found, so the caller refuses.
#[cfg(windows)]
pub fn for_client(host: &mut HostFacts, sid: &str) -> bool {
    use super::volumes::sys::volume_of;
    let Some(profile) = super::registry::profile_of(sid) else {
        return false;
    };
    let Some(volume) = volume_of(&profile) else {
        return false;
    };
    apply_client(
        host,
        volume,
        volume_of(&format!(r"{profile}\AppData\Local")),
    );
    true
}

/// The system folder from `GetSystemDirectoryW`, never from an inherited variable.
#[cfg(windows)]
#[must_use]
pub fn system_directory() -> Option<String> {
    use super::handle::from_wide;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0_u16; 260];
    // SAFETY: `buf` is writable and its length in characters is passed.
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
    (len > 0).then(|| from_wide(&buf))
}

/// Does `path` exist? Uses `FindFirstFileW`, which sees hidden and locked system files such
/// as `pagefile.sys` that `std::fs::metadata` cannot open.
#[cfg(windows)]
#[must_use]
pub fn file_exists(path: &str) -> bool {
    use super::handle::wide;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    let name = wide(path);
    // SAFETY: an all-zero `WIN32_FIND_DATAW` is a valid value for the API to overwrite.
    let mut data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `data` is a live out struct.
    let find = unsafe { FindFirstFileW(name.as_ptr(), &mut data) };
    if find == INVALID_HANDLE_VALUE {
        return false;
    }
    // SAFETY: `find` is a live search handle, closed once.
    unsafe { FindClose(find) };
    true
}

#[cfg(windows)]
fn battery() -> Option<Battery> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS {
        ACLineStatus: 255,
        BatteryFlag: 255,
        BatteryLifePercent: 255,
        SystemStatusFlag: 0,
        BatteryLifeTime: 0,
        BatteryFullLifeTime: 0,
    };
    // SAFETY: `status` is a live out struct of the documented type.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    battery_of(
        status.ACLineStatus,
        status.BatteryFlag,
        status.BatteryLifePercent,
    )
}
