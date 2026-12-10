//! Names for ports and destinations.

use std::net::{IpAddr, SocketAddr};

use sweeploom_core::NetProto;
use sweeploom_network::NameSource;

/// Well-known name of a service port, or `tcp/8080` / `udp/5000`.
#[must_use]
pub(crate) fn service(proto: NetProto, port: u16) -> String {
    let known = match (proto, port) {
        (_, 0) => Some("-"),
        (NetProto::Tcp, 80) => Some("HTTP"),
        (NetProto::Tcp, 443) => Some("HTTPS"),
        (NetProto::Tcp, 8080) => Some("HTTP-alt"),
        (NetProto::Tcp, 8443) => Some("HTTPS-alt"),
        (NetProto::Tcp, 853) => Some("DoT"),
        (NetProto::Tcp, 22) => Some("SSH"),
        (NetProto::Tcp, 3389) => Some("RDP"),
        (NetProto::Tcp, 5432) => Some("Postgres"),
        (NetProto::Tcp, 3306) => Some("MySQL"),
        (NetProto::Tcp, 6379) => Some("Redis"),
        (NetProto::Tcp, 27017) => Some("MongoDB"),
        (NetProto::Tcp, 9418) => Some("git"),
        (NetProto::Tcp, 993) => Some("IMAPS"),
        (NetProto::Tcp, 465 | 587) => Some("SMTP"),
        (NetProto::Tcp, 5228) => Some("push"),
        (_, 53) => Some("DNS"),
        (NetProto::Udp, 443) => Some("QUIC"),
        (NetProto::Udp, 5353) => Some("mDNS"),
        (NetProto::Udp, 123) => Some("NTP"),
        (NetProto::Udp, 1900) => Some("SSDP"),
        (NetProto::Udp, 3478) => Some("STUN"),
        _ => None,
    };
    known.map_or_else(
        || {
            let proto = match proto {
                NetProto::Tcp => "tcp",
                NetProto::Udp => "udp",
            };
            format!("{proto}/{port}")
        },
        str::to_owned,
    )
}

const SECOND_LEVEL: [&str; 7] = ["co", "com", "net", "org", "gov", "ac", "ne"];
const COUNTRY: [&str; 15] = [
    "uk", "au", "jp", "br", "cn", "in", "kr", "tr", "ua", "nz", "za", "mx", "sg", "hk", "tw",
];

/// Group a host for the destination column: the registrable domain
/// (`lb-1.github.com` -> `github.com`). Addresses, local labels and operator
/// names pass through.
#[must_use]
pub(crate) fn group(host: &str) -> String {
    let host = host.trim();
    if host.contains(char::is_whitespace) {
        return host.to_owned();
    }
    let host = host.trim_end_matches('.');
    if host.is_empty() || host.parse::<IpAddr>().is_ok() {
        return host.to_owned();
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() <= 2 {
        return host.to_owned();
    }
    let lower = |label: &str| label.to_ascii_lowercase();
    let tld = lower(labels[labels.len() - 1]);
    let second = lower(labels[labels.len() - 2]);
    let take = if COUNTRY.contains(&tld.as_str()) && SECOND_LEVEL.contains(&second.as_str()) {
        3
    } else {
        2
    };
    labels[labels.len() - take..].join(".")
}

/// Loopback on either family, including an IPv4 address inside an IPv6 one.
#[must_use]
pub(crate) fn is_loopback(addr: &SocketAddr) -> bool {
    match addr.ip() {
        IpAddr::V4(ip) => ip.is_loopback(),
        IpAddr::V6(ip) => {
            ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// How a destination name was found, for tooltips.
#[must_use]
pub(crate) fn source_label(source: NameSource) -> &'static str {
    match source {
        NameSource::Local => "local label",
        NameSource::ReverseDns => "reverse DNS",
        NameSource::Owner => "network owner",
        NameSource::Address => "address",
    }
}

/// Source of the name shown for `remote`. Reads the resolver cache only.
#[must_use]
pub(crate) fn name_source(remote: &SocketAddr) -> NameSource {
    sweeploom_network::name_source(remote.ip())
}

/// Port that names the service of a flow: the local port for inbound or
/// unconnected sockets, the remote port otherwise.
#[must_use]
pub(crate) fn service_port(local: &SocketAddr, remote: Option<&SocketAddr>, inbound: bool) -> u16 {
    match remote {
        Some(remote) if !inbound => remote.port(),
        _ => local.port(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_follow_protocol_and_port() {
        assert_eq!(service(NetProto::Udp, 443), "QUIC");
        assert_eq!(service(NetProto::Tcp, 443), "HTTPS");
        assert_eq!(service(NetProto::Tcp, 53), "DNS");
        assert_eq!(service(NetProto::Udp, 53), "DNS");
        assert_eq!(service(NetProto::Tcp, 61022), "tcp/61022");
        assert_eq!(service(NetProto::Udp, 5000), "udp/5000");
        assert_eq!(service(NetProto::Tcp, 587), "SMTP");
    }

    #[test]
    fn hosts_group_by_registrable_domain() {
        assert_eq!(group("lb-1.github.com"), "github.com");
        assert_eq!(group("a.b.co.uk"), "b.co.uk");
        assert_eq!(group("github.com"), "github.com");
        assert_eq!(group("140.82.112.21"), "140.82.112.21");
        assert_eq!(group("2606:4700::1111"), "2606:4700::1111");
        assert_eq!(group("this computer"), "this computer");
        assert_eq!(group("Cloudflare"), "Cloudflare");
        assert_eq!(
            group("Amazon Web Services Inc."),
            "Amazon Web Services Inc."
        );
        assert_eq!(group("edge.example.com."), "example.com");
    }

    #[test]
    fn loopback_covers_both_families() {
        for text in ["127.0.0.1:80", "[::1]:80", "[::ffff:127.0.0.1]:80"] {
            assert!(is_loopback(&text.parse().unwrap()), "{text}");
        }
        assert!(!is_loopback(&"8.8.8.8:53".parse().unwrap()));
    }

    #[test]
    fn the_service_port_depends_on_direction() {
        let local: SocketAddr = "10.0.0.2:51000".parse().unwrap();
        let remote: SocketAddr = "1.2.3.4:443".parse().unwrap();
        assert_eq!(service_port(&local, Some(&remote), false), 443);
        let local: SocketAddr = "10.0.0.2:8080".parse().unwrap();
        let remote: SocketAddr = "1.2.3.4:51000".parse().unwrap();
        assert_eq!(service_port(&local, Some(&remote), true), 8080);
        assert_eq!(service_port(&local, None, false), 8080);
    }
}
