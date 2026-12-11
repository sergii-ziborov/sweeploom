//! Names of well-known service ports. A name is a hint about what usually
//! listens there, not proof of what does.

use sweeploom_core::NetProto;

/// `(port, protocol or both, name)`. Ports that are risky to leave open to a
/// network are marked by [`is_admin_port`].
const KNOWN: &[(u16, Option<NetProto>, &str)] = &[
    (20, Some(NetProto::Tcp), "FTP data"),
    (21, Some(NetProto::Tcp), "FTP"),
    (22, Some(NetProto::Tcp), "SSH"),
    (23, Some(NetProto::Tcp), "Telnet"),
    (25, Some(NetProto::Tcp), "SMTP"),
    (53, None, "DNS"),
    (67, Some(NetProto::Udp), "DHCP server"),
    (68, Some(NetProto::Udp), "DHCP client"),
    (69, Some(NetProto::Udp), "TFTP"),
    (80, Some(NetProto::Tcp), "HTTP"),
    (110, Some(NetProto::Tcp), "POP3"),
    (123, Some(NetProto::Udp), "NTP"),
    (135, None, "RPC endpoint mapper"),
    (137, Some(NetProto::Udp), "NetBIOS name"),
    (138, Some(NetProto::Udp), "NetBIOS datagram"),
    (139, Some(NetProto::Tcp), "NetBIOS session"),
    (143, Some(NetProto::Tcp), "IMAP"),
    (161, Some(NetProto::Udp), "SNMP"),
    (389, None, "LDAP"),
    (443, Some(NetProto::Tcp), "HTTPS"),
    (443, Some(NetProto::Udp), "QUIC"),
    (445, Some(NetProto::Tcp), "SMB file sharing"),
    (500, Some(NetProto::Udp), "IPsec IKE"),
    (515, Some(NetProto::Tcp), "LPD printing"),
    (548, Some(NetProto::Tcp), "AFP file sharing"),
    (554, Some(NetProto::Tcp), "RTSP"),
    (631, None, "IPP printing"),
    (636, Some(NetProto::Tcp), "LDAPS"),
    (873, Some(NetProto::Tcp), "rsync"),
    (902, Some(NetProto::Tcp), "VMware"),
    (993, Some(NetProto::Tcp), "IMAPS"),
    (1433, Some(NetProto::Tcp), "SQL Server"),
    (1521, Some(NetProto::Tcp), "Oracle"),
    (1900, Some(NetProto::Udp), "SSDP / UPnP"),
    (2049, None, "NFS"),
    (2375, Some(NetProto::Tcp), "Docker (no TLS)"),
    (2376, Some(NetProto::Tcp), "Docker (TLS)"),
    (3000, Some(NetProto::Tcp), "Dev server"),
    (3306, Some(NetProto::Tcp), "MySQL"),
    (3389, Some(NetProto::Tcp), "Remote Desktop"),
    (3478, Some(NetProto::Udp), "STUN"),
    (3702, Some(NetProto::Udp), "WS-Discovery"),
    (4173, Some(NetProto::Tcp), "Vite preview"),
    (5000, Some(NetProto::Tcp), "Dev server"),
    (5040, Some(NetProto::Tcp), "Windows device discovery"),
    (5173, Some(NetProto::Tcp), "Vite"),
    (5353, Some(NetProto::Udp), "mDNS"),
    (5355, Some(NetProto::Udp), "LLMNR"),
    (5432, Some(NetProto::Tcp), "PostgreSQL"),
    (5357, Some(NetProto::Tcp), "WS-Discovery (HTTP)"),
    (5900, Some(NetProto::Tcp), "VNC"),
    (5985, Some(NetProto::Tcp), "WinRM (HTTP)"),
    (5986, Some(NetProto::Tcp), "WinRM (HTTPS)"),
    (6379, Some(NetProto::Tcp), "Redis"),
    (6443, Some(NetProto::Tcp), "Kubernetes API"),
    (7680, Some(NetProto::Tcp), "Delivery Optimization"),
    (8000, Some(NetProto::Tcp), "Dev server"),
    (8080, Some(NetProto::Tcp), "HTTP (alternate)"),
    (8443, Some(NetProto::Tcp), "HTTPS (alternate)"),
    (8888, Some(NetProto::Tcp), "Jupyter"),
    (9090, Some(NetProto::Tcp), "Web console"),
    (9200, Some(NetProto::Tcp), "Elasticsearch"),
    (9229, Some(NetProto::Tcp), "Node.js inspector"),
    (11434, Some(NetProto::Tcp), "Ollama"),
    (27017, Some(NetProto::Tcp), "MongoDB"),
    (49152, Some(NetProto::Tcp), "Windows RPC (dynamic)"),
];

/// Ports that give control of the computer or its data to whoever connects.
const ADMIN: &[u16] = &[
    21, 22, 23, 135, 139, 445, 1433, 2375, 3306, 3389, 5432, 5900, 5985, 5986, 6379, 9200, 27017,
];

/// The usual service on `port`, when there is one.
#[must_use]
pub fn known_port_name(proto: NetProto, port: u16) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|(known, only, _)| *known == port && only.is_none_or(|only| only == proto))
        .map(|(_, _, name)| *name)
}

/// True for a port that hands out remote control or data (RDP, SMB, SSH,
/// databases): worth a second look when it listens beyond this computer.
#[must_use]
pub fn is_admin_port(port: u16) -> bool {
    ADMIN.contains(&port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_depends_on_the_protocol_when_the_port_is_shared() {
        assert_eq!(known_port_name(NetProto::Tcp, 443), Some("HTTPS"));
        assert_eq!(known_port_name(NetProto::Udp, 443), Some("QUIC"));
        assert_eq!(known_port_name(NetProto::Udp, 53), Some("DNS"));
        assert_eq!(known_port_name(NetProto::Tcp, 53), Some("DNS"));
        assert_eq!(known_port_name(NetProto::Udp, 22), None);
        assert_eq!(known_port_name(NetProto::Tcp, 40001), None);
    }

    #[test]
    fn admin_ports_have_a_name_too() {
        for port in ADMIN {
            assert!(
                known_port_name(NetProto::Tcp, *port).is_some(),
                "port {port} is marked admin but has no name"
            );
            assert!(is_admin_port(*port));
        }
        assert!(!is_admin_port(8080));
    }

    #[test]
    fn the_table_has_no_duplicate_entries() {
        for (at, (port, proto, _)) in KNOWN.iter().enumerate() {
            let twice = KNOWN[at + 1..]
                .iter()
                .any(|(other, only, _)| other == port && only == proto);
            assert!(!twice, "port {port} is listed twice");
        }
    }
}
