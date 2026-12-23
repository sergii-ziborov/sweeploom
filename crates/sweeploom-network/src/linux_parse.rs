//! Pure parsing of `/proc/net/{tcp,tcp6,udp,udp6}`. No I/O, so it is tested on every OS.
//!
//! The kernel prints each address as native-endian 32-bit words (`%08X`), so
//! the bytes of each word come back with `to_ne_bytes`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use sweeploom_core::{NetProto, NetState};

use super::Endpoint;

/// One socket row: inode and endpoint.
pub(crate) type Row = (u64, Endpoint);

/// Decode `0100007F:1F90` (v4) or a 32-hex-digit v6 address with its port.
pub(crate) fn parse_addr(field: &str) -> Option<SocketAddr> {
    let (ip, port) = field.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let ip = match ip.len() {
        8 => IpAddr::V4(Ipv4Addr::from(word(ip)?)),
        32 => {
            let mut octets = [0_u8; 16];
            for (index, chunk) in octets.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                chunk.copy_from_slice(&word(ip.get(index * 8..index * 8 + 8)?)?);
            }
            IpAddr::V6(Ipv6Addr::from(octets))
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

fn word(hex: &str) -> Option<[u8; 4]> {
    if hex.len() != 8 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(u32::to_ne_bytes)
}

/// `include/net/tcp_states.h`.
pub(crate) fn tcp_state(hex: &str) -> NetState {
    match u8::from_str_radix(hex, 16).unwrap_or(0) {
        0x01 => NetState::Established,
        0x02 => NetState::SynSent,
        0x03 => NetState::SynReceived,
        0x04 => NetState::FinWait1,
        0x05 => NetState::FinWait2,
        0x06 => NetState::TimeWait,
        0x07 => NetState::Closed,
        0x08 => NetState::CloseWait,
        0x09 => NetState::LastAck,
        0x0A => NetState::Listen,
        0x0B => NetState::Closing,
        _ => NetState::Unknown,
    }
}

/// One data line of a `/proc/net` socket table. The header line returns `None`.
pub(crate) fn parse_line(line: &str, proto: NetProto) -> Option<Row> {
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 10 {
        return None;
    }
    let local = parse_addr(cols[1])?;
    let remote = parse_addr(cols[2])?;
    let inode: u64 = cols[9].parse().ok()?;
    let state = match proto {
        NetProto::Tcp => tcp_state(cols[3]),
        NetProto::Udp => NetState::Bound,
    };
    Some((
        inode,
        Endpoint::new(proto, local, Some(remote), state, None),
    ))
}

/// All rows of one table's text.
pub(crate) fn parse_table(text: &str, proto: NetProto) -> Vec<Row> {
    text.lines()
        .skip(1)
        .filter_map(|line| parse_line(line, proto))
        .collect()
}

/// `socket:[12345]` → 12345.
pub(crate) fn socket_inode(target: &str) -> Option<u64> {
    target
        .strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

#[cfg(test)]
#[path = "linux_parse_tests.rs"]
mod tests;
