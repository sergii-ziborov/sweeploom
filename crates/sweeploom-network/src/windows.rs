//! Owner-PID sockets via `netstat2` (IPHLPAPI). Bytes come from `windows_estats`.

use std::net::SocketAddr;

use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
use sweeploom_core::{NetProto, NetState};

use super::{Endpoint, PidTable};

/// Load TCP/UDP endpoints keyed by owning PID.
#[must_use]
pub(crate) fn load() -> PidTable {
    let Ok(sockets) = get_sockets_info(
        AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6,
        ProtocolFlags::TCP | ProtocolFlags::UDP,
    ) else {
        return PidTable::default();
    };
    let mut table = PidTable::default();
    for socket in sockets {
        let endpoint = match socket.protocol_socket_info {
            ProtocolSocketInfo::Tcp(tcp) => Endpoint::new(
                NetProto::Tcp,
                SocketAddr::new(tcp.local_addr, tcp.local_port),
                Some(SocketAddr::new(tcp.remote_addr, tcp.remote_port)),
                state_of(tcp.state),
                None,
            ),
            ProtocolSocketInfo::Udp(udp) => Endpoint::new(
                NetProto::Udp,
                SocketAddr::new(udp.local_addr, udp.local_port),
                None,
                NetState::Bound,
                None,
            ),
        };
        for pid in socket.associated_pids {
            table.by_pid.entry(pid).or_default().push(endpoint.clone());
        }
    }
    table
}

/// `netstat2` state to the shared model. `DeleteTcb` is a closing TCB.
pub(crate) fn state_of(state: TcpState) -> NetState {
    match state {
        TcpState::Closed | TcpState::DeleteTcb => NetState::Closed,
        TcpState::Listen => NetState::Listen,
        TcpState::SynSent => NetState::SynSent,
        TcpState::SynReceived => NetState::SynReceived,
        TcpState::Established => NetState::Established,
        TcpState::FinWait1 => NetState::FinWait1,
        TcpState::FinWait2 => NetState::FinWait2,
        TcpState::CloseWait => NetState::CloseWait,
        TcpState::Closing => NetState::Closing,
        TcpState::LastAck => NetState::LastAck,
        TcpState::TimeWait => NetState::TimeWait,
        TcpState::Unknown => NetState::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tcp_states_map_one_to_one() {
        assert_eq!(state_of(TcpState::Listen), NetState::Listen);
        assert_eq!(state_of(TcpState::Established), NetState::Established);
        assert_eq!(state_of(TcpState::TimeWait), NetState::TimeWait);
        assert_eq!(state_of(TcpState::CloseWait), NetState::CloseWait);
        assert_eq!(state_of(TcpState::DeleteTcb), NetState::Closed);
        assert_eq!(state_of(TcpState::SynReceived), NetState::SynReceived);
    }

    #[test]
    fn live_table_reports_our_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let table = load();
        let ours = table.by_pid.get(&std::process::id()).expect("own sockets");
        assert!(ours.iter().any(|item| {
            item.proto == NetProto::Tcp && item.state == NetState::Listen && item.local_port == port
        }));
    }
}
