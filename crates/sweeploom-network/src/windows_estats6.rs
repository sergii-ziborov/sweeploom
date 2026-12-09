//! IPv6 TCP ESTATS: `GetExtendedTcpTable(AF_INET6)` + `GetPerTcp6ConnectionEStats`.
//!
//! Keys drop the IPv6 scope id so they join the `netstat2` rows, which carry none.

use std::mem::size_of;
use std::net::{IpAddr, Ipv6Addr};
use std::ptr;

use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetPerTcp6ConnectionEStats, MIB_TCP6ROW, SetPerTcp6ConnectionEStats, TCP_ESTATS_DATA_ROD_v0,
    TCP_ESTATS_DATA_RW_v0,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET6, IN6_ADDR, IN6_ADDR_0};

use super::windows_estats::{
    ConnRow, TCP_ESTATS_DATA, empty_rod, port_of, read_table, u32_le, win_ok,
};
use crate::flows::ConnKey;

/// `MIB_TCP6ROW_OWNER_PID`: 16 + 4 + 4 + 16 + 4 + 4 + 4 + 4 bytes.
const ROW_SIZE: usize = 56;

struct Row6 {
    local: [u8; 16],
    local_scope: u32,
    local_port: u32,
    remote: [u8; 16],
    remote_scope: u32,
    remote_port: u32,
    state: u32,
    pid: u32,
}

/// IPv6 connection rows with ESTATS counters where they could be read.
pub(crate) fn read_rows() -> Vec<ConnRow> {
    let buf = read_table(u32::from(AF_INET6));
    parse_table(&buf)
        .into_iter()
        .map(|row| ConnRow {
            pid: row.pid,
            key: key_of(&row),
            bytes: row_bytes(&row),
        })
        .collect()
}

fn key_of(row: &Row6) -> ConnKey {
    (
        IpAddr::V6(Ipv6Addr::from(row.local)),
        port_of(row.local_port),
        IpAddr::V6(Ipv6Addr::from(row.remote)),
        port_of(row.remote_port),
    )
}

fn parse_table(buf: &[u8]) -> Vec<Row6> {
    let Some(head) = buf.get(..4) else {
        return Vec::new();
    };
    let count = u32_le(head, 0) as usize;
    let mut rows = Vec::new();
    for index in 0..count {
        let start = 4 + index * ROW_SIZE;
        let Some(slice) = buf.get(start..start + ROW_SIZE) else {
            break;
        };
        rows.push(Row6 {
            local: addr16(slice, 0),
            local_scope: u32_le(slice, 16),
            local_port: u32_le(slice, 20),
            remote: addr16(slice, 24),
            remote_scope: u32_le(slice, 40),
            remote_port: u32_le(slice, 44),
            state: u32_le(slice, 48),
            pid: u32_le(slice, 52),
        });
    }
    rows
}

fn addr16(slice: &[u8], at: usize) -> [u8; 16] {
    slice
        .get(at..at + 16)
        .and_then(|bytes| bytes.try_into().ok())
        .unwrap_or([0; 16])
}

fn row_bytes(row: &Row6) -> Option<(u64, u64)> {
    let tcp = MIB_TCP6ROW {
        State: row.state as i32,
        LocalAddr: IN6_ADDR {
            u: IN6_ADDR_0 { Byte: row.local },
        },
        dwLocalScopeId: row.local_scope,
        dwLocalPort: row.local_port,
        RemoteAddr: IN6_ADDR {
            u: IN6_ADDR_0 { Byte: row.remote },
        },
        dwRemoteScopeId: row.remote_scope,
        dwRemotePort: row.remote_port,
    };
    let enable = TCP_ESTATS_DATA_RW_v0 {
        EnableCollection: true,
    };
    // SAFETY: `tcp` and `enable` are live stack values of the documented types;
    // the size argument is exactly `size_of` the RW struct.
    let set = unsafe {
        SetPerTcp6ConnectionEStats(
            &tcp,
            TCP_ESTATS_DATA,
            ptr::from_ref(&enable).cast(),
            0,
            size_of::<TCP_ESTATS_DATA_RW_v0>() as u32,
            0,
        )
    };
    if !win_ok(set) {
        return None;
    }
    let mut rod = empty_rod();
    // SAFETY: `rod` is a live ROD struct and its exact size is passed; null
    // RW/ROS pointers come with zero sizes as the API allows.
    let got = unsafe {
        GetPerTcp6ConnectionEStats(
            &tcp,
            TCP_ESTATS_DATA,
            ptr::null_mut(),
            0,
            0,
            ptr::null_mut(),
            0,
            0,
            ptr::from_mut(&mut rod).cast(),
            0,
            size_of::<TCP_ESTATS_DATA_ROD_v0>() as u32,
        )
    };
    win_ok(got).then_some((rod.DataBytesIn, rod.DataBytesOut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::NetworkManagement::IpHelper::MIB_TCP6ROW_OWNER_PID;

    #[test]
    fn row_layout_matches_windows_sys() {
        assert_eq!(size_of::<MIB_TCP6ROW_OWNER_PID>(), ROW_SIZE);
        assert_eq!(std::mem::offset_of!(MIB_TCP6ROW_OWNER_PID, dwLocalPort), 20);
        assert_eq!(
            std::mem::offset_of!(MIB_TCP6ROW_OWNER_PID, ucRemoteAddr),
            24
        );
        assert_eq!(std::mem::offset_of!(MIB_TCP6ROW_OWNER_PID, dwState), 48);
        assert_eq!(std::mem::offset_of!(MIB_TCP6ROW_OWNER_PID, dwOwningPid), 52);
    }

    #[test]
    fn v6_key_drops_the_scope_and_joins_a_socket_row() {
        let mut buf = 1_u32.to_le_bytes().to_vec();
        let local: Ipv6Addr = "fe80::1".parse().unwrap();
        let remote: Ipv6Addr = "2606:4700::6812:1cea".parse().unwrap();
        buf.extend_from_slice(&local.octets());
        buf.extend_from_slice(&7_u32.to_le_bytes());
        buf.extend_from_slice(&[0xc3, 0x50, 0, 0]);
        buf.extend_from_slice(&remote.octets());
        buf.extend_from_slice(&0_u32.to_le_bytes());
        buf.extend_from_slice(&[0x01, 0xbb, 0, 0]);
        buf.extend_from_slice(&5_u32.to_le_bytes());
        buf.extend_from_slice(&99_u32.to_le_bytes());
        let rows = parse_table(&buf);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].pid, rows[0].local_scope), (99, 7));
        let local = std::net::SocketAddr::new(IpAddr::V6(local), 50_000);
        let remote = std::net::SocketAddr::new(IpAddr::V6(remote), 443);
        assert_eq!(key_of(&rows[0]), crate::flows::conn_key(local, remote));
        assert!(parse_table(&buf[..buf.len() - 1]).is_empty());
    }
}
