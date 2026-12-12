//! Process connections. Missing capability is never displayed as zero activity.

#![cfg_attr(not(test), warn(missing_docs))]

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use sweeploom_core::{NetProto, NetState, NetworkSnapshot, ProcessKey};
use sweeploom_platform::NetworkCapability;

pub use localtime::local_utc_offset_secs;
pub use names::{NameSource, name_source};
pub use ports::{
    Assessment, Exposure, Firewall, FirewallVerdict, LinuxFirewall, Listener, MacFirewall,
    MacState, Scope, WinPolicy, assess, firewall, is_admin_port, known_port_name, scope_of,
};
pub use services::{hosted_services, service_label};
pub use stop_access::{StopAccess, stop_access};

/// Operator of a published address range, when SweepLoom knows it. Reads a
/// built-in table only; nothing is looked up online.
#[must_use]
pub fn owner_of(ip: IpAddr) -> Option<&'static str> {
    nets::owner(ip)
}

/// One socket of a process, as the platform reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// Transport protocol.
    pub proto: NetProto,
    /// Local address and port.
    pub local: SocketAddr,
    /// Remote address and port, when connected.
    pub remote_addr: Option<SocketAddr>,
    /// TCP state; `Bound` for UDP.
    pub state: NetState,
    /// Local port.
    pub local_port: u16,
    /// Remote host:port if connected (display form of `remote_addr`).
    pub remote: Option<String>,
    /// True when TCP LISTEN or an unconnected UDP socket.
    pub listening: bool,
    /// Interface or control name taken from this socket. Empty when it names none.
    pub link: Option<String>,
}

impl Endpoint {
    /// Build an endpoint. An all-zero remote counts as no remote.
    #[must_use]
    pub fn new(
        proto: NetProto,
        local: SocketAddr,
        remote: Option<SocketAddr>,
        state: NetState,
        link: Option<String>,
    ) -> Self {
        let remote_addr = remote.filter(|addr| state != NetState::Listen && !unset(*addr));
        Self {
            proto,
            local,
            remote_addr,
            state,
            local_port: local.port(),
            remote: remote_addr.map(|addr| addr.to_string()),
            listening: state == NetState::Listen
                || (proto == NetProto::Udp && remote_addr.is_none()),
            link,
        }
    }

    /// A socket that only names a link (macOS control and driver sockets).
    #[must_use]
    pub fn link_only(link: String) -> Self {
        Self::new(
            NetProto::Tcp,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            None,
            NetState::Unknown,
            Some(link),
        )
    }
}

fn unset(addr: SocketAddr) -> bool {
    addr.port() == 0 && addr.ip().is_unspecified()
}

/// Sockets of every process, plus the pids whose list a platform cap cut short.
#[derive(Default)]
pub(crate) struct PidTable {
    pub(crate) by_pid: HashMap<u32, Vec<Endpoint>>,
    pub(crate) truncated: HashSet<u32>,
}

/// Attach connection metadata to snapshots. Byte rates stay capability-gated.
#[must_use]
pub fn enrich_network(processes: &mut [sweeploom_core::ProcessSnapshot]) -> NetworkCapability {
    let connections = connections_supported();
    if !connections {
        return NetworkCapability {
            connections: false,
            byte_rates: false,
        };
    }
    #[cfg(target_os = "macos")]
    if !macos::ready() {
        let _ = macos::load();
        return NetworkCapability {
            connections: false,
            byte_rates: false,
        };
    }
    let table = load_pid_endpoints();
    let (bytes, per_conn) = load_bytes();
    let byte_rates = bytes.is_some();
    for process in processes {
        let endpoints = table
            .by_pid
            .get(&process.pid)
            .map_or(&[][..], Vec::as_slice);
        let process_bytes = bytes
            .as_ref()
            .and_then(|map| map.get(&process.pid).copied());
        process.network = snapshot_from(
            endpoints,
            process_bytes,
            byte_rates.then_some(&per_conn),
            table.truncated.contains(&process.pid),
        );
    }
    NetworkCapability {
        connections: true,
        byte_rates,
    }
}

/// Current platform capability. Byte rates require a successful ESTATS sample.
#[must_use]
pub fn current_capability() -> NetworkCapability {
    NetworkCapability {
        connections: connections_supported(),
        byte_rates: false,
    }
}

fn connections_supported() -> bool {
    cfg!(any(target_os = "linux", windows, target_os = "macos"))
}

/// `bytes` is this pid's delta (None: no byte capability), `per_conn` the
/// per-connection totals when ESTATS ran, `truncated` a platform cap hit.
fn snapshot_from(
    endpoints: &[Endpoint],
    bytes: Option<(u64, u64)>,
    per_conn: Option<&HashMap<flows::ConnKey, (u64, u64)>>,
    truncated: bool,
) -> NetworkSnapshot {
    let byte_rates = bytes.is_some();
    let (rx, tx) = bytes.unwrap_or((0, 0));
    let (flows, cut) = flows::build(endpoints, per_conn);
    NetworkSnapshot {
        connections_available: true,
        byte_rate_available: byte_rates,
        observed_rx_bytes: if byte_rates { rx } else { 0 },
        observed_tx_bytes: if byte_rates { tx } else { 0 },
        listening_ports: endpoints
            .iter()
            .filter(|item| item.listening)
            .map(|item| item.local_port)
            .collect(),
        remotes: endpoints
            .iter()
            .filter_map(|item| item.remote.clone())
            .collect(),
        peers: peers::attach(endpoints),
        links: side_links(endpoints),
        flows,
        flows_truncated: truncated || cut,
    }
}

fn side_links(endpoints: &[Endpoint]) -> Vec<String> {
    let mut links = Vec::new();
    for item in endpoints {
        let Some(link) = item.link.clone() else {
            continue;
        };
        if item.remote.is_some() || links.contains(&link) {
            continue;
        }
        links.push(link);
    }
    links
}

fn load_pid_endpoints() -> PidTable {
    #[cfg(target_os = "linux")]
    {
        linux::load()
    }
    #[cfg(windows)]
    {
        windows::load()
    }
    #[cfg(target_os = "macos")]
    {
        macos::load()
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        PidTable::default()
    }
}

/// Per-pid deltas since SweepLoom started watching, and per-connection totals.
fn load_bytes() -> flows::ByteMaps {
    #[cfg(windows)]
    {
        windows_estats::load()
    }
    #[cfg(not(windows))]
    {
        (None, HashMap::new())
    }
}

/// Look up endpoints for a process key. PID reuse is the caller's problem;
/// they must confirm the key is still live.
#[must_use]
pub fn endpoints_for(_key: ProcessKey) -> Vec<Endpoint> {
    Vec::new()
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_estats;
#[cfg(windows)]
mod windows_estats6;

#[cfg(target_os = "linux")]
mod linux;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_parse;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_fds;
#[cfg(target_os = "macos")]
mod macos_flow;
#[cfg(target_os = "macos")]
mod macos_link;

mod flows;
mod localtime;
mod names;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod names_unix;
#[cfg(windows)]
mod names_win;
mod nets;
mod peers;
mod ports;
mod services;
#[cfg(windows)]
mod services_win;
mod stop_access;

#[cfg(test)]
mod lib_tests;
