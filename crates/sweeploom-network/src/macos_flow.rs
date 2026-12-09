//! One `socket_fdinfo` buffer → endpoint: addresses, TCP state, UDP.
//!
//! Offsets are into `struct socket_fdinfo` (`proc_info.h`): `proc_fileinfo` is
//! 24 bytes, `socket_info` follows, and `in_sockinfo` starts at 264. They match
//! `macos_link.rs`, which was confirmed with `offsetof` on the SDK.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use sweeploom_core::{NetProto, NetState};

use super::Endpoint;

pub(super) const SOCKET_INFO: usize = 792;
/// `soi_protocol`: after `vinfo_stat` (136 B), `soi_so`, `soi_pcb`, `soi_type`.
const SOCK_PROTOCOL: usize = 180;
pub(super) const SOCK_KIND: usize = 256;
pub(super) const REMOTE_PORT: usize = 264;
pub(super) const LOCAL_PORT: usize = 268;
pub(super) const VFLAG: usize = 288;
/// `insi_faddr`; the v4 address sits in its last four bytes.
pub(super) const REMOTE_V6: usize = 296;
pub(super) const REMOTE_V4: usize = 308;
/// `insi_laddr`, same layout.
pub(super) const LOCAL_V6: usize = 312;
pub(super) const LOCAL_V4: usize = 324;
pub(super) const TCP_STATE: usize = 344;
const INI_IPV4: u8 = 0x1;
const INI_IPV6: u8 = 0x2;
pub(super) const KIND_IN: i32 = 1;
pub(super) const KIND_TCP: i32 = 2;
/// `SOCKINFO_NDRV` and `SOCKINFO_KERN_CTL` in `proc_info.h`.
const KIND_NDRV: i32 = 4;
const KIND_KCTL: i32 = 6;
const IPPROTO_UDP: i32 = 17;

pub(super) fn endpoint_from_socket(info: &[u8]) -> Option<Endpoint> {
    if info.len() < SOCKET_INFO {
        return None;
    }
    let kind = i32_at(info, SOCK_KIND)?;
    if kind == KIND_NDRV || kind == KIND_KCTL {
        return super::macos_link::link_of(info, kind).map(Endpoint::link_only);
    }
    let proto = match kind {
        KIND_TCP => NetProto::Tcp,
        KIND_IN if i32_at(info, SOCK_PROTOCOL)? == IPPROTO_UDP => NetProto::Udp,
        _ => return None,
    };
    let local_port = port_at(info, LOCAL_PORT)?;
    if local_port == 0 {
        return None;
    }
    let local = SocketAddr::new(addr_at(info, LOCAL_V4, LOCAL_V6), local_port);
    let remote_port = port_at(info, REMOTE_PORT)?;
    let remote = (remote_port > 0)
        .then(|| SocketAddr::new(addr_at(info, REMOTE_V4, REMOTE_V6), remote_port));
    let state = match proto {
        NetProto::Tcp => tcp_state(i32_at(info, TCP_STATE)?),
        NetProto::Udp => NetState::Bound,
    };
    let link = super::macos_link::link_of(info, kind);
    Some(Endpoint::new(proto, local, remote, state, link))
}

/// `netinet/tcp_fsm.h`.
pub(super) fn tcp_state(raw: i32) -> NetState {
    match raw {
        0 => NetState::Closed,
        1 => NetState::Listen,
        2 => NetState::SynSent,
        3 => NetState::SynReceived,
        4 => NetState::Established,
        5 => NetState::CloseWait,
        6 => NetState::FinWait1,
        7 => NetState::Closing,
        8 => NetState::LastAck,
        9 => NetState::FinWait2,
        10 => NetState::TimeWait,
        _ => NetState::Unknown,
    }
}

fn addr_at(info: &[u8], v4: usize, v6: usize) -> IpAddr {
    let flag = info.get(VFLAG).copied().unwrap_or(0);
    if flag & INI_IPV4 == INI_IPV4
        && let Some(bytes) = info
            .get(v4..v4 + 4)
            .and_then(|item| <[u8; 4]>::try_from(item).ok())
    {
        return IpAddr::V4(Ipv4Addr::from(bytes));
    }
    if flag & INI_IPV6 == INI_IPV6
        && let Some(bytes) = info
            .get(v6..v6 + 16)
            .and_then(|item| <[u8; 16]>::try_from(item).ok())
    {
        return IpAddr::V6(Ipv6Addr::from(bytes));
    }
    IpAddr::V4(Ipv4Addr::UNSPECIFIED)
}

fn port_at(info: &[u8], at: usize) -> Option<u16> {
    let raw = i32_at(info, at)?;
    Some(u16::from_be(raw as u16))
}

pub(super) fn i32_at(info: &[u8], at: usize) -> Option<i32> {
    let bytes: [u8; 4] = info.get(at..at + 4)?.try_into().ok()?;
    Some(i32::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tcp_info(state: i32, local: u16, remote: u16) -> Vec<u8> {
        let mut info = vec![0_u8; SOCKET_INFO];
        info[SOCK_KIND..SOCK_KIND + 4].copy_from_slice(&KIND_TCP.to_le_bytes());
        info[TCP_STATE..TCP_STATE + 4].copy_from_slice(&state.to_le_bytes());
        let local = i32::from(u16::to_be(local));
        let remote = i32::from(u16::to_be(remote));
        info[LOCAL_PORT..LOCAL_PORT + 4].copy_from_slice(&local.to_le_bytes());
        info[REMOTE_PORT..REMOTE_PORT + 4].copy_from_slice(&remote.to_le_bytes());
        info
    }

    #[test]
    fn listen_port_uses_network_order() {
        let endpoint = endpoint_from_socket(&tcp_info(1, 443, 0)).expect("listen");
        assert!(endpoint.listening);
        assert_eq!(endpoint.state, NetState::Listen);
        assert_eq!(endpoint.local_port, 443);
        assert!(endpoint.remote.is_none());
    }

    #[test]
    fn established_tcp_keeps_both_addresses() {
        let mut info = tcp_info(4, 51000, 443);
        info[VFLAG] = INI_IPV4;
        info[REMOTE_V4..REMOTE_V4 + 4].copy_from_slice(&[1, 2, 3, 4]);
        info[LOCAL_V4..LOCAL_V4 + 4].copy_from_slice(&[10, 0, 0, 2]);
        let endpoint = endpoint_from_socket(&info).expect("tcp");
        assert!(!endpoint.listening);
        assert_eq!(endpoint.state, NetState::Established);
        assert_eq!(endpoint.remote.as_deref(), Some("1.2.3.4:443"));
        assert_eq!(endpoint.local, "10.0.0.2:51000".parse().unwrap());
    }

    #[test]
    fn established_tcp_formats_ipv6() {
        let mut info = tcp_info(4, 51000, 443);
        info[VFLAG] = INI_IPV6;
        let addr: Ipv6Addr = "2001:db8::1".parse().unwrap();
        info[REMOTE_V6..REMOTE_V6 + 16].copy_from_slice(&addr.octets());
        let endpoint = endpoint_from_socket(&info).expect("tcp6");
        assert_eq!(endpoint.remote.as_deref(), Some("[2001:db8::1]:443"));
    }

    #[test]
    fn udp_is_bound_and_keeps_a_connected_remote() {
        let mut info = tcp_info(0, 5353, 0);
        info[SOCK_KIND..SOCK_KIND + 4].copy_from_slice(&KIND_IN.to_le_bytes());
        info[SOCK_PROTOCOL..SOCK_PROTOCOL + 4].copy_from_slice(&IPPROTO_UDP.to_le_bytes());
        let bound = endpoint_from_socket(&info).expect("udp");
        assert_eq!((bound.proto, bound.state), (NetProto::Udp, NetState::Bound));
        assert!(bound.listening);
        info[REMOTE_PORT..REMOTE_PORT + 4]
            .copy_from_slice(&i32::from(u16::to_be(443)).to_le_bytes());
        info[VFLAG] = INI_IPV4;
        info[REMOTE_V4..REMOTE_V4 + 4].copy_from_slice(&[142, 250, 1, 1]);
        let quic = endpoint_from_socket(&info).expect("udp connected");
        assert_eq!(quic.remote.as_deref(), Some("142.250.1.1:443"));
        info[SOCK_PROTOCOL..SOCK_PROTOCOL + 4].copy_from_slice(&1_i32.to_le_bytes());
        assert!(
            endpoint_from_socket(&info).is_none(),
            "raw ICMP is not a flow"
        );
    }
}
