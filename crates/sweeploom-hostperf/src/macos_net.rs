//! macOS interface counters from `getifaddrs`: `en*` links and `utun*` VPNs. Read-only;
//! compiled on macOS only.

use crate::{IfDetail, IfKind, IfTotals};

fn kind_of(name: &str) -> Option<IfKind> {
    if name.starts_with("en") {
        Some(IfKind::Ethernet)
    } else if name.starts_with("utun") {
        Some(IfKind::Vpn)
    } else {
        None
    }
}

/// Bytes of `en*` (hardware) and `utun*` (VPN) links from the `AF_LINK` entries.
pub(super) fn interfaces() -> Vec<IfTotals> {
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `list` receives a linked list freed below with freeifaddrs.
    if unsafe { libc::getifaddrs(&raw mut list) } != 0 {
        return out;
    }
    let mut node = list;
    while !node.is_null() {
        // SAFETY: the node belongs to the list, which is alive.
        let item = unsafe { &*node };
        node = item.ifa_next;
        if item.ifa_addr.is_null() || item.ifa_data.is_null() {
            continue;
        }
        // SAFETY: the address is valid for the entry's lifetime.
        if i32::from(unsafe { (*item.ifa_addr).sa_family }) != libc::AF_LINK {
            continue;
        }
        // SAFETY: the name is a NUL-terminated C string.
        let name = unsafe { std::ffi::CStr::from_ptr(item.ifa_name) }
            .to_string_lossy()
            .into_owned();
        let Some(kind) = kind_of(&name) else {
            continue;
        };
        // SAFETY: for AF_LINK entries `ifa_data` points to an `if_data`.
        let data = unsafe { &*item.ifa_data.cast::<libc::if_data>() };
        out.push(IfTotals {
            id: name.clone(),
            name,
            kind,
            speed_bps: Some(u64::from(data.ifi_baudrate)).filter(|b| *b > 0),
            rx: u64::from(data.ifi_ibytes),
            tx: u64::from(data.ifi_obytes),
        });
    }
    // SAFETY: the list came from getifaddrs and is freed once.
    unsafe { libc::freeifaddrs(list) };
    out
}

pub(super) fn net_detail() -> Vec<IfDetail> {
    interfaces()
        .into_iter()
        .map(|t| IfDetail {
            id: t.id,
            description: t.name.clone(),
            name: t.name,
            kind: Some(t.kind),
            up: true,
            rx_speed_bps: t.speed_bps,
            ..IfDetail::default()
        })
        .collect()
}
