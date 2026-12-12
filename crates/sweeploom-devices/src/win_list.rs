//! Windows: which volumes are present right now (GUID paths only, no volume facts).

use std::io;
use std::ptr::null;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
};
use windows_sys::Win32::Storage::FileSystem::{FindFirstVolumeW, FindNextVolumeW, FindVolumeClose};
use windows_sys::Win32::System::Ioctl::GUID_DEVINTERFACE_VOLUME;

use crate::win_volume::{from_wide, guid_of_link};

/// `CR_BUFFER_SMALL`: the list grew between the size call and the list call.
const BUFFER_SMALL: u32 = 26;

fn interface_links() -> io::Result<Vec<String>> {
    let class = GUID_DEVINTERFACE_VOLUME;
    for _ in 0..3 {
        let mut len = 0u32;
        // SAFETY: `class` and `len` live for the call; the optional device id is null; flag 0
        // is `CM_GET_DEVICE_INTERFACE_LIST_PRESENT`.
        let status = unsafe {
            CM_Get_Device_Interface_List_SizeW(&raw mut len, &raw const class, null(), 0)
        };
        if status != 0 {
            return Err(io::Error::other(format!("device interface list: {status}")));
        }
        let mut buf = vec![0u16; len as usize + 1];
        // SAFETY: `class` lives for the call; `buf` holds `len` units as passed.
        let status = unsafe {
            CM_Get_Device_Interface_ListW(&raw const class, null(), buf.as_mut_ptr(), len, 0)
        };
        match status {
            0 => {
                return Ok(buf
                    .split(|unit| *unit == 0)
                    .filter(|part| !part.is_empty())
                    .map(String::from_utf16_lossy)
                    .collect());
            }
            BUFFER_SMALL => {}
            other => return Err(io::Error::other(format!("device interface list: {other}"))),
        }
    }
    Err(io::Error::other("device interface list kept changing"))
}

fn enumerate_volumes() -> Vec<String> {
    let mut name = [0u16; 64];
    // SAFETY: `name` holds 64 units, as the length says.
    let handle = unsafe { FindFirstVolumeW(name.as_mut_ptr(), name.len() as u32) };
    if handle.is_null() || handle as isize == -1 {
        return Vec::new();
    }
    let mut found = vec![from_wide(&name)];
    // SAFETY: `handle` came from `FindFirstVolumeW`; `name` holds 64 units.
    while unsafe { FindNextVolumeW(handle, name.as_mut_ptr(), name.len() as u32) } != 0 {
        found.push(from_wide(&name));
    }
    // SAFETY: `handle` is a live find handle, closed once.
    unsafe { FindVolumeClose(handle) };
    found
}

/// GUID paths of every present volume. The device interface list is the primary source; the
/// mount manager's own list answers when no interface link can be mapped.
pub(crate) fn present_volumes() -> io::Result<Vec<String>> {
    let mut guids: Vec<String> = interface_links()
        .unwrap_or_default()
        .iter()
        .filter_map(|link| guid_of_link(link))
        .collect();
    if guids.is_empty() {
        guids = enumerate_volumes();
    }
    guids.sort();
    guids.dedup();
    Ok(guids)
}
