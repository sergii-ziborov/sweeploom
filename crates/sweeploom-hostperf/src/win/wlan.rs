//! The Wi-Fi association of every wireless adapter (WLAN API). Read-only queries; Windows may hide
//! the network name and BSSID unless the app has location permission, so those can be `None`.

use std::collections::HashMap;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::{
    WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanEnumInterfaces,
    WlanFreeMemory, WlanOpenHandle, WlanQueryInterface, wlan_intf_opcode_channel_number,
    wlan_intf_opcode_current_connection, wlan_intf_opcode_rssi,
};
use windows_sys::core::GUID;

use super::calc::guid_text;
use super::wifi_text::{auth_name, bssid_text, channel_mhz, phy_name};
use crate::{WifiBand, WifiInfo};

/// Query one opcode; `f` reads the returned buffer, which is freed afterwards.
fn query<T>(
    handle: HANDLE,
    id: &GUID,
    opcode: i32,
    f: impl FnOnce(*const u8, u32) -> Option<T>,
) -> Option<T> {
    let mut size = 0_u32;
    let mut data = std::ptr::null_mut();
    // SAFETY: the handle is open, `id` is a valid GUID and the out pointers are valid.
    let status = unsafe {
        WlanQueryInterface(
            handle,
            id,
            opcode,
            std::ptr::null(),
            &raw mut size,
            &raw mut data,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || data.is_null() {
        return None;
    }
    let out = f(data.cast::<u8>().cast_const(), size);
    // SAFETY: the buffer came from WlanQueryInterface and is freed once.
    unsafe { WlanFreeMemory(data) };
    out
}

fn connection(handle: HANDLE, id: &GUID) -> Option<WifiInfo> {
    let mut info = query(
        handle,
        id,
        wlan_intf_opcode_current_connection,
        |ptr, size| {
            if (size as usize) < std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                return None;
            }
            // SAFETY: the buffer holds a whole WLAN_CONNECTION_ATTRIBUTES.
            let c = unsafe { ptr.cast::<WLAN_CONNECTION_ATTRIBUTES>().read_unaligned() };
            let a = c.wlanAssociationAttributes;
            let len = (a.dot11Ssid.uSSIDLength as usize).min(32);
            let ssid = String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..len]).into_owned();
            Some(WifiInfo {
                ssid: (!ssid.is_empty()).then_some(ssid),
                bssid: bssid_text(&a.dot11Bssid),
                signal_pct: u8::try_from(a.wlanSignalQuality.min(100)).ok(),
                phy: phy_name(a.dot11PhyType).map(str::to_owned),
                security: auth_name(c.wlanSecurityAttributes.dot11AuthAlgorithm).map(str::to_owned),
                rx_rate_mbps: Some(a.ulRxRate / 1000).filter(|r| *r > 0),
                tx_rate_mbps: Some(a.ulTxRate / 1000).filter(|r| *r > 0),
                ..WifiInfo::default()
            })
        },
    )?;
    let read_u32 = |ptr: *const u8, size: u32| {
        // SAFETY: the buffer holds at least four bytes when `size` says so.
        (size >= 4).then(|| unsafe { ptr.cast::<u32>().read_unaligned() })
    };
    info.channel = query(handle, id, wlan_intf_opcode_channel_number, read_u32);
    info.rssi_dbm = query(handle, id, wlan_intf_opcode_rssi, read_u32)
        .and_then(|v| i16::try_from(v as i32).ok());
    info.frequency_mhz = info.channel.and_then(channel_mhz);
    info.band = info.frequency_mhz.and_then(WifiBand::from_mhz);
    Some(info)
}

/// Association per adapter GUID (`{...}`, upper case).
#[must_use]
pub fn associations() -> HashMap<String, WifiInfo> {
    let mut out = HashMap::new();
    let (mut version, mut handle) = (0_u32, std::ptr::null_mut());
    // SAFETY: client version 2, valid out pointers.
    if unsafe { WlanOpenHandle(2, std::ptr::null(), &raw mut version, &raw mut handle) } != 0 {
        return out;
    }
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    // SAFETY: the handle is open; `list` receives a buffer freed below.
    if unsafe { WlanEnumInterfaces(handle, std::ptr::null(), &raw mut list) } == 0
        && !list.is_null()
    {
        // SAFETY: the list holds `dwNumberOfItems` entries after its header.
        let items = unsafe {
            std::slice::from_raw_parts(
                (*list).InterfaceInfo.as_ptr(),
                (*list).dwNumberOfItems as usize,
            )
        };
        for item in items {
            let g = item.InterfaceGuid;
            if let Some(info) = connection(handle, &g) {
                out.insert(guid_text(g.data1, g.data2, g.data3, g.data4), info);
            }
        }
        // SAFETY: the list came from WlanEnumInterfaces and is freed once.
        unsafe { WlanFreeMemory(list.cast()) };
    }
    // SAFETY: the handle is open and closed once.
    unsafe { WlanCloseHandle(handle, std::ptr::null()) };
    out
}
