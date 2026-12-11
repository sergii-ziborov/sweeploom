//! What the firewall says about one listener, and the exposure verdict that
//! combines it with the bind scope. The reasoning is kept as sentences so the
//! screen can show why, not only what.

use sweeploom_core::NetProto;

use super::known::is_admin_port;
use super::scope::Scope;

/// The inbound verdict of the host firewall for one listening port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirewallVerdict {
    /// An enabled allow rule matches. `subnet_only` when it admits only the
    /// local subnet.
    Allowed {
        /// Rule name as the firewall shows it.
        rule: String,
        /// The rule admits only the local network.
        subnet_only: bool,
    },
    /// An enabled block rule matches.
    Blocked {
        /// Rule name as the firewall shows it.
        rule: String,
    },
    /// The firewall is on and no rule matches: inbound is blocked by default.
    NoAllowRule,
    /// The firewall is on, no rule matches and inbound is allowed by default.
    DefaultAllow,
    /// The firewall is switched off.
    Off,
    /// macOS application firewall: it decides per program, not per port.
    PerApp {
        /// The firewall is on.
        on: bool,
    },
    /// Not readable here; the text says why.
    Unknown(String),
}

impl FirewallVerdict {
    /// Short label for a table cell.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Allowed {
                subnet_only: true, ..
            } => "Allowed (local subnet)",
            Self::Allowed { .. } => "Allowed",
            Self::Blocked { .. } => "Blocked",
            Self::NoAllowRule => "Blocked (no rule)",
            Self::DefaultAllow => "Allowed (default)",
            Self::Off => "Firewall off",
            Self::PerApp { on: true } => "Per-app rules",
            Self::PerApp { on: false } => "Firewall off",
            Self::Unknown(_) => "Unknown",
        }
    }

    /// One sentence for the detail pane.
    #[must_use]
    pub fn explain(&self) -> String {
        match self {
            Self::Allowed { rule, subnet_only } => {
                let reach = if *subnet_only {
                    "from the local subnet only"
                } else {
                    "from any address"
                };
                format!("The inbound rule \"{rule}\" allows connections {reach}.")
            }
            Self::Blocked { rule } => {
                format!("The inbound rule \"{rule}\" blocks connections. Block rules win over allow rules.")
            }
            Self::NoAllowRule => {
                "The firewall is on and no inbound rule allows this port or program, so connections from other computers are blocked by default.".to_owned()
            }
            Self::DefaultAllow => {
                "The firewall is on, but its default for inbound connections is Allow and no rule blocks this one.".to_owned()
            }
            Self::Off => "The firewall is switched off for every network profile.".to_owned(),
            Self::PerApp { on: true } => {
                "The application firewall is on. It filters per program, not per port: signed programs are let in automatically, others are asked about.".to_owned()
            }
            Self::PerApp { on: false } => "The application firewall is off.".to_owned(),
            Self::Unknown(why) => format!("The firewall could not be read: {why}"),
        }
    }

    /// True when the verdict stops other computers.
    #[must_use]
    pub fn stops_inbound(&self) -> bool {
        matches!(self, Self::Blocked { .. } | Self::NoAllowRule)
    }
}

/// How far a listener can plausibly be reached from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Exposure {
    /// Only programs on this computer.
    LocalOnly,
    /// Computers on the local network.
    Lan,
    /// Possibly the Internet, when the network lets traffic in.
    Internet,
}

impl Exposure {
    /// Label for a table cell.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LocalOnly => "Local only",
            Self::Lan => "LAN",
            Self::Internet => "Possibly Internet",
        }
    }
}

/// An exposure and the reasons for it, one sentence each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    /// The verdict.
    pub exposure: Exposure,
    /// Why, most important first.
    pub reasons: Vec<String>,
}

/// Combine the bind scope with the firewall verdict. A guess: SweepLoom does
/// not see the router, so "Possibly Internet" is the cautious end of the scale.
#[must_use]
pub fn assess(
    scope: Scope,
    firewall: &FirewallVerdict,
    proto: NetProto,
    port: u16,
    ipv6: bool,
) -> Assessment {
    let mut reasons = vec![scope.explain().to_owned()];
    let exposure = match scope {
        Scope::Localhost => {
            reasons.push("The firewall is not consulted for loopback traffic.".to_owned());
            Exposure::LocalOnly
        }
        Scope::Lan | Scope::Public | Scope::AllInterfaces => {
            reasons.push(firewall.explain());
            reached(scope, firewall, &mut reasons)
        }
    };
    if exposure == Exposure::Internet {
        internet_notes(proto, port, ipv6, scope, &mut reasons);
    }
    Assessment { exposure, reasons }
}

fn reached(scope: Scope, firewall: &FirewallVerdict, reasons: &mut Vec<String>) -> Exposure {
    if firewall.stops_inbound() {
        return Exposure::LocalOnly;
    }
    let subnet_rule = matches!(
        firewall,
        FirewallVerdict::Allowed {
            subnet_only: true,
            ..
        }
    );
    // A private address is not routed on the Internet.
    if subnet_rule || scope == Scope::Lan {
        return Exposure::Lan;
    }
    if matches!(firewall, FirewallVerdict::Unknown(_)) {
        reasons.push("Without the firewall state, the cautious reading is kept.".to_owned());
    }
    Exposure::Internet
}

fn internet_notes(proto: NetProto, port: u16, ipv6: bool, scope: Scope, reasons: &mut Vec<String>) {
    if scope == Scope::Public {
        reasons.push("The address is public: no router NAT sits in front of it.".to_owned());
    } else if ipv6 {
        reasons.push(
            "IPv6 has no NAT: with a global IPv6 address the allow rule is the only barrier."
                .to_owned(),
        );
    } else {
        reasons.push(
            "Behind a home router the port is reachable from the Internet only when it is forwarded; from the local network it is open.".to_owned(),
        );
    }
    if is_admin_port(port) {
        reasons.push(format!(
            "{} port {port} gives remote control or data access: close it unless you need it.",
            if proto == NetProto::Tcp { "TCP" } else { "UDP" }
        ));
    }
}

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod tests;
