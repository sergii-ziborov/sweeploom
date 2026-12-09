//! TCP ESTATS byte counters via IP Helper (`GetPerTcpConnectionEStats`).
//!
//! Enabling collection requires membership in Administrators (Microsoft Learn:
//! SetPerTcpConnectionEStats). If that fails, byte rates stay unavailable and
//! are never shown as zero. IPv6 rows come from `windows_estats6`.

use std::collections::HashMap;
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr};
use std::ptr;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetPerTcpConnectionEStats, MIB_TCPROW_LH, MIB_TCPROW_LH_0,
    SetPerTcpConnectionEStats, TCP_ESTATS_DATA_ROD_v0, TCP_ESTATS_DATA_RW_v0, TCP_ESTATS_TYPE,
    TCP_TABLE_OWNER_PID_CONNECTIONS,
};
use windows_sys::Win32::Networking::WinSock::AF_INET;

use crate::flows::{ByteMaps, ConnKey};

/// `TcpConnectionEstatsData` — Microsoft Learn `TCP_ESTATS_TYPE`.
pub(crate) const TCP_ESTATS_DATA: TCP_ESTATS_TYPE = 1;

/// `MIB_TCPROW_OWNER_PID`: six little-endian `DWORD`s.
const ROW_SIZE: usize = 24;

/// One connection row with its counters when ESTATS could read them.
pub(crate) struct ConnRow {
    pub(crate) pid: u32,
    pub(crate) key: ConnKey,
    pub(crate) bytes: Option<(u64, u64)>,
}

struct TcpRowOwnerPid {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
    owning_pid: u32,
}

static BASELINE: Mutex<Option<HashMap<u32, (u64, u64)>>> = Mutex::new(None);

/// Per-pid payload bytes since SweepLoom started watching, and per-connection totals.
///
/// The per-pid map is `None` when ESTATS could not be enabled on any row; it is
/// `Some` and empty on the first successful sample (deltas start next).
pub(crate) fn load() -> ByteMaps {
    let mut now: HashMap<u32, (u64, u64)> = HashMap::new();
    let mut per_conn = HashMap::new();
    let rows = read_rows()
        .into_iter()
        .chain(super::windows_estats6::read_rows());
    for row in rows {
        let Some((rx, tx)) = row.bytes else {
            continue;
        };
        per_conn.insert(row.key, (rx, tx));
        let entry = now.entry(row.pid).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(rx);
        entry.1 = entry.1.saturating_add(tx);
    }
    if now.is_empty() {
        return (None, HashMap::new());
    }
    (deltas(now), per_conn)
}

fn deltas(now: HashMap<u32, (u64, u64)>) -> Option<HashMap<u32, (u64, u64)>> {
    let Ok(mut guard) = BASELINE.lock() else {
        return None;
    };
    let Some(base) = guard.as_mut() else {
        *guard = Some(now);
        return Some(HashMap::new());
    };
    let mut out = HashMap::new();
    for (pid, (rx, tx)) in &now {
        let (brx, btx) = base.entry(*pid).or_insert((*rx, *tx));
        if *rx < *brx || *tx < *btx {
            *brx = *rx;
            *btx = *tx;
        }
        out.insert(*pid, (rx.saturating_sub(*brx), tx.saturating_sub(*btx)));
    }
    base.retain(|pid, _| now.contains_key(pid));
    Some(out)
}

pub(crate) fn win_ok(status: u32) -> bool {
    status == NO_ERROR || status == ERROR_SUCCESS
}

fn read_rows() -> Vec<ConnRow> {
    let buf = read_table(u32::from(AF_INET));
    parse_owner_pid_table(&buf)
        .into_iter()
        .map(|row| ConnRow {
            pid: row.owning_pid,
            key: key_of(&row),
            bytes: row_bytes(&row),
        })
        .collect()
}

fn key_of(row: &TcpRowOwnerPid) -> ConnKey {
    (
        IpAddr::V4(Ipv4Addr::from(row.local_addr.to_le_bytes())),
        port_of(row.local_port),
        IpAddr::V4(Ipv4Addr::from(row.remote_addr.to_le_bytes())),
        port_of(row.remote_port),
    )
}

/// Ports sit in network byte order in the low two bytes of the `DWORD`.
pub(crate) fn port_of(raw: u32) -> u16 {
    let bytes = raw.to_le_bytes();
    u16::from_be_bytes([bytes[0], bytes[1]])
}

fn row_bytes(row: &TcpRowOwnerPid) -> Option<(u64, u64)> {
    let mut tcp = MIB_TCPROW_LH {
        Anonymous: MIB_TCPROW_LH_0 { dwState: row.state },
        dwLocalAddr: row.local_addr,
        dwLocalPort: row.local_port,
        dwRemoteAddr: row.remote_addr,
        dwRemotePort: row.remote_port,
    };
    let enable = TCP_ESTATS_DATA_RW_v0 {
        EnableCollection: true,
    };
    // SAFETY: `tcp` and `enable` are live stack values of the documented types;
    // the size argument is exactly `size_of` the RW struct.
    let set = unsafe {
        SetPerTcpConnectionEStats(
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
        GetPerTcpConnectionEStats(
            ptr::from_mut(&mut tcp),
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

pub(crate) fn empty_rod() -> TCP_ESTATS_DATA_ROD_v0 {
    TCP_ESTATS_DATA_ROD_v0 {
        DataBytesOut: 0,
        DataSegsOut: 0,
        DataBytesIn: 0,
        DataSegsIn: 0,
        SegsOut: 0,
        SegsIn: 0,
        SoftErrors: 0,
        SoftErrorReason: 0,
        SndUna: 0,
        SndNxt: 0,
        SndMax: 0,
        ThruBytesAcked: 0,
        RcvNxt: 0,
        ThruBytesReceived: 0,
    }
}

fn query_tcp_table(buf: &mut [u32], family: u32, size: &mut u32) -> u32 {
    let ptr = if buf.is_empty() {
        ptr::null_mut()
    } else {
        buf.as_mut_ptr().cast()
    };
    // SAFETY: `ptr` is null with `*size == 0` (size probe) or points at `buf`,
    // which is 4-aligned and holds at least `*size` bytes.
    unsafe { GetExtendedTcpTable(ptr, size, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) }
}

/// Owner-pid connection table for `family` as bytes. Empty on any failure.
pub(crate) fn read_table(family: u32) -> Vec<u8> {
    let mut size = 0_u32;
    query_tcp_table(&mut [], family, &mut size);
    for _ in 0..3 {
        if size < 4 {
            return Vec::new();
        }
        let mut words = vec![0_u32; (size as usize).div_ceil(4)];
        let mut got = (words.len() * 4) as u32;
        let status = query_tcp_table(&mut words, family, &mut got);
        if win_ok(status) {
            let len = (got as usize).min(words.len() * 4);
            return words
                .iter()
                .flat_map(|word| word.to_le_bytes())
                .take(len)
                .collect();
        }
        if status != ERROR_INSUFFICIENT_BUFFER {
            return Vec::new();
        }
        size = got.saturating_add(1024);
    }
    Vec::new()
}

fn parse_owner_pid_table(buf: &[u8]) -> Vec<TcpRowOwnerPid> {
    let Some(count) = buf.get(..4) else {
        return Vec::new();
    };
    let count = u32_le(count, 0) as usize;
    let mut rows = Vec::new();
    for index in 0..count {
        let start = 4 + index * ROW_SIZE;
        let Some(slice) = buf.get(start..start + ROW_SIZE) else {
            break;
        };
        rows.push(TcpRowOwnerPid {
            state: u32_le(slice, 0),
            local_addr: u32_le(slice, 4),
            local_port: u32_le(slice, 8),
            remote_addr: u32_le(slice, 12),
            remote_port: u32_le(slice, 16),
            owning_pid: u32_le(slice, 20),
        });
    }
    rows
}

pub(crate) fn u32_le(slice: &[u8], offset: usize) -> u32 {
    slice
        .get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_layout_matches_windows_sys() {
        use windows_sys::Win32::NetworkManagement::IpHelper::MIB_TCPROW_OWNER_PID;
        assert_eq!(size_of::<MIB_TCPROW_OWNER_PID>(), ROW_SIZE);
        assert_eq!(std::mem::offset_of!(MIB_TCPROW_OWNER_PID, dwOwningPid), 20);
    }

    #[test]
    fn parse_skips_truncated_rows() {
        let mut buf = vec![1, 0, 0, 0];
        buf.extend_from_slice(&[0_u8; 8]);
        assert!(parse_owner_pid_table(&buf).is_empty());
    }

    #[test]
    fn v4_row_keys_by_host_order_ports() {
        let mut buf = vec![1, 0, 0, 0];
        buf.extend_from_slice(&5_u32.to_le_bytes());
        buf.extend_from_slice(&[127, 0, 0, 1]);
        buf.extend_from_slice(&[0x1f, 0x90, 0, 0]);
        buf.extend_from_slice(&[140, 82, 112, 3]);
        buf.extend_from_slice(&[0x01, 0xbb, 0, 0]);
        buf.extend_from_slice(&4242_u32.to_le_bytes());
        let rows = parse_owner_pid_table(&buf);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].owning_pid, 4242);
        assert_eq!(rows[0].state, 5);
        let local: std::net::SocketAddr = "127.0.0.1:8080".parse().unwrap();
        let remote: std::net::SocketAddr = "140.82.112.3:443".parse().unwrap();
        assert_eq!(key_of(&rows[0]), crate::flows::conn_key(local, remote));
    }
}
