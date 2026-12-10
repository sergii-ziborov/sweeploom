//! The filter box: free text, `port:N` or `pid:N`.

use sweeploom_core::NetProto;

use super::flow_rows::FlowRow;
use super::flow_tint::state_label;

/// A parsed filter box.
pub(super) enum Needle {
    All,
    Port(u16),
    Pid(u32),
    Text(String),
}

impl Needle {
    pub(super) fn parse(text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            return Self::All;
        }
        if let Some(port) = text
            .strip_prefix("port:")
            .and_then(|v| v.trim().parse().ok())
        {
            return Self::Port(port);
        }
        if let Some(pid) = text
            .strip_prefix("pid:")
            .and_then(|v| v.trim().parse().ok())
        {
            return Self::Pid(pid);
        }
        Self::Text(text.to_lowercase())
    }

    pub(super) fn matches(&self, row: &FlowRow) -> bool {
        match self {
            Self::All => true,
            Self::Port(port) => row.local_port == *port || row.remote_port == Some(*port),
            Self::Pid(pid) => row.pid == *pid,
            Self::Text(text) => {
                let hay = format!(
                    "{} {} {} {} {} {} {} {}",
                    row.process,
                    row.pid,
                    row.service,
                    row.local,
                    row.remote,
                    row.host,
                    state_label(row.state),
                    if row.proto == NetProto::Tcp {
                        "tcp"
                    } else {
                        "udp"
                    },
                );
                hay.to_lowercase().contains(text)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use sweeploom_core::{NetState, ProcessKey};

    use super::super::flow_history::FlowKey;
    use super::*;

    fn row(process: &str, remote: &str, host: &str) -> FlowRow {
        let local: std::net::SocketAddr = "10.0.0.2:50000".parse().unwrap();
        let remote_addr: std::net::SocketAddr = remote.parse().unwrap();
        FlowRow {
            key: FlowKey {
                owner: ProcessKey {
                    pid: 7,
                    started_at_unix_ms: 1,
                },
                proto: NetProto::Tcp,
                local,
                remote: Some(remote_addr),
            },
            no: 1,
            owner: ProcessKey {
                pid: 7,
                started_at_unix_ms: 1,
            },
            pid: 7,
            process: process.to_owned(),
            proto: NetProto::Tcp,
            service: "HTTPS".to_owned(),
            local: local.to_string(),
            remote: remote.to_owned(),
            host: host.to_owned(),
            state: NetState::Established,
            state_since: SystemTime::UNIX_EPOCH,
            closed: false,
            loopback: false,
            preexisting: false,
            first_seen: SystemTime::UNIX_EPOCH,
            closed_at: None,
            rx: None,
            tx: None,
            rate: None,
            local_port: 50000,
            remote_port: Some(remote_addr.port()),
        }
    }

    #[test]
    fn filters_match_text_ports_and_pids() {
        let item = row("node.exe", "140.82.112.21:443", "github.com");
        assert!(Needle::parse("").matches(&item));
        assert!(Needle::parse("GitHub").matches(&item));
        assert!(Needle::parse("port:443").matches(&item));
        assert!(Needle::parse("port:50000").matches(&item));
        assert!(!Needle::parse("port:80").matches(&item));
        assert!(Needle::parse("pid:7").matches(&item));
        assert!(!Needle::parse("pid:8").matches(&item));
        assert!(!Needle::parse("cloudflare").matches(&item));
        assert!(Needle::parse("estab").matches(&item));
    }
}
