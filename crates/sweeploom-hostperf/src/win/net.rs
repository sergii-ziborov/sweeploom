//! Interfaces: counters (`GetIfTable2`), details (`GetAdaptersAddresses`) and the Wi-Fi association
//! (WLAN API). Hardware interfaces only: the `HardwareInterface` flag set and the filter flag clear.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, GetIfTable2, IP_ADAPTER_ADDRESSES_LH, MIB_IF_TABLE2,
};
use windows_sys::Win32::Networking::WinSock::SOCKET_ADDRESS;
use windows_sys::core::GUID;

use super::calc::{guid_text, if_kind, is_shown, mac_text};
use super::pdh::{wide_buf, wide_to_string};
use crate::{IfDetail, IfKind, IfTotals};

const DHCP_ENABLED: u32 = 0x4;
const OPER_UP: i32 = 1;

fn guid(g: &GUID) -> String {
    guid_text(g.data1, g.data2, g.data3, g.data4)
}

/// Cumulative bytes of every hardware interface that is up or has moved bytes.
#[must_use]
pub fn totals() -> Vec<IfTotals> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: `table` receives a buffer that is freed below with FreeMibTable.
    if unsafe { GetIfTable2(&raw mut table) } != 0 || table.is_null() {
        return Vec::new();
    }
    // SAFETY: the table holds `NumEntries` rows right after its count.
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let mut out = Vec::new();
    for row in rows {
        let flags = row.InterfaceAndOperStatusFlags._bitfield;
        let (hardware, filter) = (flags & 1 != 0, flags & 2 != 0);
        if !is_shown(hardware, filter, row.Type) {
            continue;
        }
        if row.OperStatus != OPER_UP && row.InOctets + row.OutOctets == 0 {
            continue;
        }
        out.push(IfTotals {
            id: guid(&row.InterfaceGuid),
            name: wide_buf(&row.Alias),
            kind: if_kind(row.Type),
            speed_bps: (row.ReceiveLinkSpeed > 0 && row.ReceiveLinkSpeed != u64::MAX)
                .then_some(row.ReceiveLinkSpeed),
            rx: row.InOctets,
            tx: row.OutOctets,
        });
    }
    // SAFETY: the table came from GetIfTable2 and is freed once.
    unsafe { FreeMibTable(table.cast()) };
    out
}

/// The address in a `SOCKET_ADDRESS`, as text.
fn address(socket: &SOCKET_ADDRESS) -> Option<String> {
    let ptr = socket.lpSockaddr.cast::<u8>();
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the sockaddr is `iSockaddrLength` bytes, at least the family field.
    let bytes =
        unsafe { std::slice::from_raw_parts(ptr, usize::try_from(socket.iSockaddrLength).ok()?) };
    match u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]) {
        2 => {
            let a = bytes.get(4..8)?;
            Some(Ipv4Addr::new(a[0], a[1], a[2], a[3]).to_string())
        }
        23 => {
            let a: [u8; 16] = bytes.get(8..24)?.try_into().ok()?;
            Some(Ipv6Addr::from(a).to_string())
        }
        _ => None,
    }
}

/// Walk a linked list of address entries that start with `Anonymous`, then `Next`, then `Address`.
macro_rules! walk {
    ($first:expr, $each:expr) => {{
        let mut node = $first;
        let mut guard = 0;
        while !node.is_null() && guard < 64 {
            // SAFETY: the list belongs to the adapter buffer, which is alive.
            let item = unsafe { &*node };
            ($each)(item);
            node = item.Next;
            guard += 1;
        }
    }};
}

fn adapter(a: &IP_ADAPTER_ADDRESSES_LH) -> IfDetail {
    let mut detail = IfDetail {
        // SAFETY: the strings belong to the adapter buffer and are NUL-terminated.
        name: unsafe { wide_to_string(a.FriendlyName) },
        // SAFETY: as above.
        description: unsafe { wide_to_string(a.Description) },
        kind: Some(if_kind(a.IfType)),
        up: a.OperStatus == OPER_UP,
        mac: mac_text(&a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)]),
        mtu: Some(a.Mtu).filter(|m| *m > 0 && *m != u32::MAX),
        rx_speed_bps: Some(a.ReceiveLinkSpeed).filter(|s| *s > 0 && *s != u64::MAX),
        tx_speed_bps: Some(a.TransmitLinkSpeed).filter(|s| *s > 0 && *s != u64::MAX),
        // SAFETY: the union is the flags word on every adapter.
        dhcp: Some(unsafe { a.Anonymous2.Flags } & DHCP_ENABLED != 0),
        // SAFETY: as above.
        dns_suffix: Some(unsafe { wide_to_string(a.DnsSuffix) }).filter(|s| !s.is_empty()),
        ..IfDetail::default()
    };
    walk!(
        a.FirstUnicastAddress,
        |u: &windows_sys::Win32::NetworkManagement::IpHelper::IP_ADAPTER_UNICAST_ADDRESS_LH| {
            if let Some(text) = address(&u.Address) {
                let with_prefix = format!("{text}/{}", u.OnLinkPrefixLength);
                if text.contains(':') {
                    detail.ipv6.push(with_prefix);
                } else {
                    detail.ipv4.push(with_prefix);
                }
            }
        }
    );
    walk!(
        a.FirstGatewayAddress,
        |g: &windows_sys::Win32::NetworkManagement::IpHelper::IP_ADAPTER_GATEWAY_ADDRESS_LH| {
            detail.gateways.extend(address(&g.Address));
        }
    );
    walk!(
        a.FirstDnsServerAddress,
        |d: &windows_sys::Win32::NetworkManagement::IpHelper::IP_ADAPTER_DNS_SERVER_ADDRESS_XP| {
            detail.dns.extend(address(&d.Address));
        }
    );
    detail
}

/// Addresses, gateways, DNS, link speed and the Wi-Fi association of every shown adapter.
#[must_use]
pub fn detail() -> Vec<IfDetail> {
    let shown: HashMap<String, IfKind> = totals().into_iter().map(|t| (t.id, t.kind)).collect();
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 16_384_u32;
    let mut buffer: Vec<u64> = Vec::new();
    let mut status = 111;
    for _ in 0..3 {
        buffer = vec![0_u64; (size as usize).div_ceil(8)];
        // SAFETY: the buffer is `size` bytes and 8-aligned; on overflow `size` gets the need.
        status = unsafe {
            GetAdaptersAddresses(
                0,
                flags,
                std::ptr::null(),
                buffer.as_mut_ptr().cast(),
                &raw mut size,
            )
        };
        if status != 111 {
            break;
        }
    }
    if status != 0 {
        return Vec::new();
    }
    let wifi = super::wlan::associations();
    let mut out = Vec::new();
    let mut node = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !node.is_null() {
        // SAFETY: the list lives in `buffer`, which is alive.
        let a = unsafe { &*node };
        // SAFETY: AdapterName is the NUL-terminated GUID text.
        let id = unsafe { ansi(a.AdapterName) };
        if let Some(kind) = shown.get(&id) {
            let mut detail = adapter(a);
            detail.kind = Some(*kind);
            detail.wifi = wifi.get(&id).cloned();
            detail.id = id;
            out.push(detail);
        }
        node = a.Next;
    }
    out
}

/// Read a NUL-terminated ANSI string.
///
/// # Safety
/// `ptr` is null or points to a NUL-terminated byte string.
unsafe fn ansi(ptr: *const u8) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: the caller promises a terminating NUL.
    let text = unsafe { std::ffi::CStr::from_ptr(ptr.cast()) };
    text.to_string_lossy().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the counters: the details also ask the WLAN API, which tests leave alone.
    #[test]
    fn interface_counters_read_without_admin_and_have_guid_ids() {
        for t in totals() {
            assert!(t.id.starts_with('{') && t.id.ends_with('}'), "{}", t.name);
            assert_ne!(t.name, "");
        }
    }
}
