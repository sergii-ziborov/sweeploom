//! Per-socket flow types shared by the sampler and the UI.

use std::net::SocketAddr;

/// Transport protocol of a flow.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NetProto {
    /// TCP socket.
    Tcp,
    /// UDP socket.
    Udp,
}

/// Connection state of a flow. UDP sockets report `Bound`.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NetState {
    /// Listening for connections.
    Listen,
    /// Connect sent.
    SynSent,
    /// Connect received.
    SynReceived,
    /// Open connection.
    Established,
    /// Local close sent.
    FinWait1,
    /// Local close acknowledged.
    FinWait2,
    /// Peer closed, local side still open.
    CloseWait,
    /// Both sides closing.
    Closing,
    /// Waiting for the final acknowledgement.
    LastAck,
    /// Waiting out stray packets.
    TimeWait,
    /// No longer present.
    Closed,
    /// UDP socket bound to a port.
    Bound,
    /// State the platform did not report.
    Unknown,
}

/// One socket of a process.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NetFlow {
    /// Protocol.
    pub proto: NetProto,
    /// Local address and port.
    pub local: SocketAddr,
    /// Remote address and port, when connected.
    pub remote: Option<SocketAddr>,
    /// Connection state.
    pub state: NetState,
    /// The other side connected to a local listener.
    pub inbound: bool,
    /// Host name when lookup succeeded, otherwise the address.
    pub host: String,
    /// Received bytes on this connection, when the platform counts them.
    pub rx_bytes: Option<u64>,
    /// Transmitted bytes on this connection, when the platform counts them.
    pub tx_bytes: Option<u64>,
    /// Interface or control name, only when the socket itself names it.
    pub link: Option<String>,
}

#[cfg(all(test, feature = "serde"))]
mod tests {
    use super::*;
    use crate::NetworkSnapshot;

    #[test]
    fn net_flow_round_trips_through_json() {
        let flow = NetFlow {
            proto: NetProto::Tcp,
            local: "[2001:db8::2]:51000".parse().unwrap(),
            remote: Some("140.82.112.3:443".parse().unwrap()),
            state: NetState::Established,
            inbound: false,
            host: "lb-1.github.com".to_owned(),
            rx_bytes: Some(u64::from(u32::MAX) + 7),
            tx_bytes: None,
            link: Some("Wi-Fi".to_owned()),
        };
        let text = serde_json::to_string(&flow).unwrap();
        let back: NetFlow = serde_json::from_str(&text).unwrap();
        assert_eq!(back, flow);
    }

    #[test]
    fn snapshot_without_flow_fields_still_loads() {
        let text = r#"{"connections_available":true,"byte_rate_available":false,
            "observed_rx_bytes":0,"observed_tx_bytes":0,"listening_ports":[80],"remotes":[]}"#;
        let snap: NetworkSnapshot = serde_json::from_str(text).unwrap();
        assert!(snap.flows.is_empty());
        assert!(!snap.flows_truncated);
        assert_eq!(snap.listening_ports, vec![80]);
    }
}
