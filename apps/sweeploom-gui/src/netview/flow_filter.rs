//! The filter box: free text, `port:N` or `pid:N`, as one term or several.
//!
//! Terms are separated by whitespace and a row must match every one. A
//! double-quoted term may contain spaces (`"Google Chrome Helper" HTTPS`).

use sweeploom_core::NetProto;

use super::flow_rows::FlowRow;
use super::flow_tint::state_label;

/// A parsed filter box: every term must match.
pub(super) struct Needles(Vec<Needle>);

impl Needles {
    pub(super) fn parse(text: &str) -> Self {
        let mut needles = Vec::new();
        let mut terms = split(text).into_iter();
        while let Some(mut term) = terms.next() {
            // `port: 443` still means `port:443`.
            if matches!(term.as_str(), "port:" | "pid:")
                && let Some(value) = terms.next()
            {
                term.push_str(&value);
            }
            needles.push(Needle::parse(&term));
        }
        Self(needles)
    }

    pub(super) fn matches(&self, row: &FlowRow) -> bool {
        self.0.iter().all(|needle| needle.matches(row))
    }
}

/// Quote `text` when it has spaces, so that it stays one term.
#[must_use]
pub(crate) fn term(text: &str) -> String {
    if text.contains(char::is_whitespace) {
        format!("\"{}\"", text.replace('"', ""))
    } else {
        text.to_owned()
    }
}

fn split(text: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            '"' => quoted = !quoted,
            ch if ch.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    terms.push(std::mem::take(&mut current));
                }
            }
            ch => current.push(ch),
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

enum Needle {
    Port(u16),
    Pid(u32),
    Text(String),
}

impl Needle {
    fn parse(text: &str) -> Self {
        if let Some(port) = text.strip_prefix("port:").and_then(|v| v.parse().ok()) {
            return Self::Port(port);
        }
        if let Some(pid) = text.strip_prefix("pid:").and_then(|v| v.parse().ok()) {
            return Self::Pid(pid);
        }
        Self::Text(text.to_lowercase())
    }

    fn matches(&self, row: &FlowRow) -> bool {
        match self {
            Self::Port(port) => row.local_port == *port || row.remote_port == Some(*port),
            Self::Pid(pid) => row.pid == *pid,
            Self::Text(text) => {
                let hay = format!(
                    "{} {} {} {} {} {} {} {} {}",
                    row.process,
                    row.hosted.join(" "),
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
    use super::super::flow_last::{Last, LastKind};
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
            last: Last {
                at: SystemTime::UNIX_EPOCH,
                kind: LastKind::Open,
            },
            hosted: Vec::new(),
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
        let ok = |text: &str| Needles::parse(text).matches(&item);
        assert!(ok(""));
        assert!(ok("GitHub"));
        assert!(ok("port:443"));
        assert!(ok("port: 443"));
        assert!(ok("port:50000"));
        assert!(!ok("port:80"));
        assert!(ok("pid:7"));
        assert!(!ok("pid:8"));
        assert!(!ok("cloudflare"));
        assert!(ok("estab"));
    }

    #[test]
    fn several_terms_must_all_match() {
        let item = row("node.exe", "140.82.112.21:443", "github.com");
        let ok = |text: &str| Needles::parse(text).matches(&item);
        assert!(ok("pid:7 HTTPS"));
        assert!(!ok("pid:7 SSH"));
        assert!(!ok("pid:8 HTTPS"));
        assert!(ok("github.com HTTPS"));
        let helper = row("Google Chrome Helper", "140.82.112.21:443", "github.com");
        let ok = |text: &str| Needles::parse(text).matches(&helper);
        assert!(ok("\"Google Chrome Helper\" HTTPS"));
        assert!(ok("\"google chrome helper\""));
        assert!(!ok("\"Google Chrome\" SSH"));
        // Unquoted, the words are separate terms and both are found.
        assert!(ok("Google Helper"));
        assert_eq!(term("Google Chrome Helper"), "\"Google Chrome Helper\"");
        assert_eq!(term("github.com"), "github.com");
        assert!(ok(&format!("{} HTTPS", term("Google Chrome Helper"))));
    }
}
