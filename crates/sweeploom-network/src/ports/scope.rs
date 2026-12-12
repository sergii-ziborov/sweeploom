//! Where a listening socket is bound: which networks can even try to reach it,
//! before any firewall is asked.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The reach of a bind address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Loopback only: no other computer can connect.
    Localhost,
    /// One private or link-local interface address: the local network.
    Lan,
    /// One public address of this computer.
    Public,
    /// `0.0.0.0` or `::`: every interface the computer has.
    AllInterfaces,
}

impl Scope {
    /// Short label for a table cell.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Localhost => "Localhost",
            Self::Lan => "LAN",
            Self::Public => "Public address",
            Self::AllInterfaces => "All interfaces",
        }
    }

    /// One sentence for a tooltip.
    #[must_use]
    pub const fn explain(self) -> &'static str {
        match self {
            Self::Localhost => {
                "Bound to the loopback address: only programs on this computer can connect."
            }
            Self::Lan => {
                "Bound to one private network address: computers on that network can try to connect."
            }
            Self::Public => "Bound to one public address of this computer.",
            Self::AllInterfaces => {
                "Bound to every network interface (0.0.0.0 or ::), including Wi-Fi, Ethernet and VPNs."
            }
        }
    }
}

/// Scope of a bind address. IPv4-mapped IPv6 addresses count as the IPv4 address.
#[must_use]
pub fn scope_of(ip: IpAddr) -> Scope {
    match ip {
        IpAddr::V4(v4) => scope_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) if !v6.is_unspecified() => scope_v4(v4),
            _ => scope_v6(v6),
        },
    }
}

fn scope_v4(ip: Ipv4Addr) -> Scope {
    if ip.is_unspecified() {
        Scope::AllInterfaces
    } else if ip.is_loopback() {
        Scope::Localhost
    } else if ip.is_private() || ip.is_link_local() || is_cgnat(ip) {
        Scope::Lan
    } else {
        Scope::Public
    }
}

/// 100.64.0.0/10: carrier-grade NAT, also used by VPN overlays.
fn is_cgnat(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

fn scope_v6(ip: Ipv6Addr) -> Scope {
    let first = ip.segments()[0];
    if ip.is_unspecified() {
        Scope::AllInterfaces
    } else if ip.is_loopback() {
        Scope::Localhost
    } else if first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80 {
        // Unique local (fc00::/7) and link local (fe80::/10).
        Scope::Lan
    } else {
        Scope::Public
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(text: &str) -> Scope {
        scope_of(text.parse().expect("a test address"))
    }

    #[test]
    fn loopback_is_local_on_both_families() {
        assert_eq!(scope("127.0.0.1"), Scope::Localhost);
        assert_eq!(scope("127.8.8.8"), Scope::Localhost);
        assert_eq!(scope("::1"), Scope::Localhost);
        assert_eq!(scope("::ffff:127.0.0.1"), Scope::Localhost);
    }

    #[test]
    fn the_unspecified_address_means_every_interface() {
        assert_eq!(scope("0.0.0.0"), Scope::AllInterfaces);
        assert_eq!(scope("::"), Scope::AllInterfaces);
    }

    #[test]
    fn private_and_link_local_addresses_are_the_lan() {
        for text in [
            "10.1.2.3",
            "172.16.0.9",
            "172.31.255.1",
            "192.168.1.20",
            "169.254.7.7",
            "100.64.0.5",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.0.2",
        ] {
            assert_eq!(scope(text), Scope::Lan, "{text}");
        }
    }

    #[test]
    fn everything_else_is_a_public_address() {
        for text in [
            "8.8.8.8",
            "172.32.0.1",
            "100.128.0.1",
            "2001:db8::1",
            "2606:4700::1",
        ] {
            assert_eq!(scope(text), Scope::Public, "{text}");
        }
    }

    #[test]
    fn labels_are_distinct() {
        let all = [
            Scope::Localhost,
            Scope::Lan,
            Scope::Public,
            Scope::AllInterfaces,
        ];
        let mut labels: Vec<_> = all.iter().map(|scope| scope.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), all.len());
        assert!(all.iter().all(|scope| scope.explain().ends_with('.')));
    }
}
