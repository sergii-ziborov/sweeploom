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
