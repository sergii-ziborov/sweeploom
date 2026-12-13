//! Linux firewall state, read-only: ufw's config and rule files, and
//! `nft list ruleset`. Both usually need root for the rules themselves; what
//! cannot be read is reported as unknown, never as open or closed.

use super::Listener;
use super::linux_fw_parse::{Chain, Rule};
use super::verdict::FirewallVerdict;

/// What ufw said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ufw {
    pub enabled: bool,
    pub default_block: bool,
    /// `None` when the rule files are not readable without root.
    pub rules: Option<Vec<Rule>>,
}

/// ufw and nftables as far as they could be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinuxFirewall {
    pub(crate) ufw: Option<Ufw>,
    /// `None`: nft could not be read. `Some(None)`: readable, no input chain.
    pub(crate) nft: Option<Option<Chain>>,
}

fn hits<'a>(rules: &'a [Rule], listener: &Listener) -> impl Iterator<Item = &'a Rule> {
    let (proto, port) = (listener.proto, listener.port);
    rules.iter().filter(move |rule| {
        rule.proto.is_none_or(|only| only == proto)
            && rule
                .ports
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&port))
    })
}

fn decide(rules: &[Rule], listener: &Listener, block_default: bool) -> FirewallVerdict {
    if let Some(block) = hits(rules, listener).find(|rule| !rule.allow) {
        return FirewallVerdict::Blocked {
            rule: block.text.clone(),
        };
    }
    let allows: Vec<&Rule> = hits(rules, listener).collect();
    // The broadest allow rule is the one that names the reach.
    let open = allows.iter().find(|rule| !rule.local).or(allows.first());
    match open {
        Some(rule) => FirewallVerdict::Allowed {
            rule: rule.text.clone(),
            subnet_only: rule.local,
        },
        None if block_default => FirewallVerdict::NoAllowRule,
        None => FirewallVerdict::DefaultAllow,
    }
}

impl LinuxFirewall {
    /// A firewall from what was read.
    #[must_use]
    pub(crate) fn new(ufw: Option<Ufw>, nft: Option<Option<Chain>>) -> Self {
        Self { ufw, nft }
    }

    /// The inbound verdict for `listener`.
    #[must_use]
    pub fn verdict(&self, listener: &Listener) -> FirewallVerdict {
        if let Some(ufw) = self.ufw.as_ref().filter(|ufw| ufw.enabled) {
            return match &ufw.rules {
                Some(rules) => decide(rules, listener, ufw.default_block),
                None => FirewallVerdict::Unknown(
                    "ufw is on, but its rules can only be read as root".to_owned(),
                ),
            };
        }
        match &self.nft {
            Some(Some(chain)) => decide(&chain.rules, listener, chain.policy_drop),
            Some(None) => FirewallVerdict::Off,
            None => FirewallVerdict::Unknown(
                "ufw is off or absent and nftables can only be read as root".to_owned(),
            ),
        }
    }

    /// One line about where the verdicts come from.
    #[must_use]
    pub fn source(&self) -> String {
        let ufw = match &self.ufw {
            Some(ufw) if ufw.enabled && ufw.rules.is_some() => "ufw rules",
            Some(ufw) if ufw.enabled => "ufw (rules need root)",
            Some(_) => "ufw (off)",
            None => "no ufw",
        };
        let nft = match &self.nft {
            Some(Some(_)) => "nftables input chain",
            Some(None) => "nftables (no input chain)",
            None => "nftables (needs root)",
        };
        format!("Linux firewall, read-only: {ufw}, {nft}.")
    }
}

/// Read the files and run `nft`. Everything is optional.
#[cfg(target_os = "linux")]
pub(crate) fn load() -> super::Firewall {
    use super::linux_fw_parse::{nft_input, ufw_default_block, ufw_enabled, ufw_rules};
    let read = |path: &str| std::fs::read_to_string(path).ok();
    let ufw = read("/etc/ufw/ufw.conf")
        .and_then(|text| ufw_enabled(&text))
        .map(|enabled| {
            let v4 = read("/etc/ufw/user.rules");
            let v6 = read("/etc/ufw/user6.rules");
            let rules = v4.as_ref().map(|v4| {
                let mut rules = ufw_rules(v4);
                rules.extend(v6.iter().flat_map(|v6| ufw_rules(v6)));
                rules
            });
            Ufw {
                enabled,
                default_block: read("/etc/default/ufw").is_none_or(|text| ufw_default_block(&text)),
                rules,
            }
        });
    let nft = std::process::Command::new("nft")
        .args(["list", "ruleset"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| nft_input(&String::from_utf8_lossy(&output.stdout)));
    super::Firewall::Linux(LinuxFirewall::new(ufw, nft))
}

#[cfg(test)]
mod tests {
    use sweeploom_core::NetProto;

    use super::*;
    use crate::ports::linux_fw_parse::{nft_input, ufw_rules};

    fn listener(proto: NetProto, port: u16) -> Listener<'static> {
        Listener {
            proto,
            port,
            pid: 100,
            process: "app",
            exe: None,
            services: &[],
        }
    }

    const USER: &str = "\
### tuple ### allow tcp 22 0.0.0.0/0 any 0.0.0.0/0 in
### tuple ### allow tcp 5432 0.0.0.0/0 any 192.168.0.0/16 in
### tuple ### deny tcp 23 0.0.0.0/0 any 0.0.0.0/0 in
";

    fn ufw(enabled: bool, rules: Option<&str>) -> Option<Ufw> {
        Some(Ufw {
            enabled,
            default_block: true,
            rules: rules.map(ufw_rules),
        })
    }

    #[test]
    fn ufw_rules_decide_when_it_is_on() {
        let fw = LinuxFirewall::new(ufw(true, Some(USER)), None);
        assert!(matches!(
            fw.verdict(&listener(NetProto::Tcp, 22)),
            FirewallVerdict::Allowed {
                subnet_only: false,
                ..
            }
        ));
        assert!(matches!(
            fw.verdict(&listener(NetProto::Tcp, 5432)),
            FirewallVerdict::Allowed {
                subnet_only: true,
                ..
            }
        ));
        assert!(matches!(
            fw.verdict(&listener(NetProto::Tcp, 23)),
            FirewallVerdict::Blocked { .. }
        ));
        assert_eq!(
            fw.verdict(&listener(NetProto::Tcp, 8080)),
            FirewallVerdict::NoAllowRule
        );
        assert_eq!(
            fw.verdict(&listener(NetProto::Udp, 22)),
            FirewallVerdict::NoAllowRule
        );
    }

    #[test]
    fn unreadable_rules_are_unknown_not_open() {
        let fw = LinuxFirewall::new(ufw(true, None), None);
        assert!(matches!(
            fw.verdict(&listener(NetProto::Tcp, 22)),
            FirewallVerdict::Unknown(_)
        ));
        let nothing = LinuxFirewall::new(None, None);
        assert!(matches!(
            nothing.verdict(&listener(NetProto::Tcp, 22)),
            FirewallVerdict::Unknown(_)
        ));
        assert!(nothing.source().contains("needs root"));
    }

    #[test]
    fn nftables_decide_when_ufw_is_off() {
        let chain = nft_input(
            "table inet f {\n chain input {\n type filter hook input priority 0; policy drop;\n tcp dport 443 accept\n }\n}",
        );
        let fw = LinuxFirewall::new(ufw(false, None), Some(chain));
        assert!(matches!(
            fw.verdict(&listener(NetProto::Tcp, 443)),
            FirewallVerdict::Allowed { .. }
        ));
        assert_eq!(
            fw.verdict(&listener(NetProto::Tcp, 444)),
            FirewallVerdict::NoAllowRule
        );
        assert!(fw.source().contains("nftables input chain"));
    }

    #[test]
    fn a_readable_empty_filter_means_the_firewall_is_off() {
        let fw = LinuxFirewall::new(ufw(false, None), Some(None));
        assert_eq!(
            fw.verdict(&listener(NetProto::Tcp, 22)),
            FirewallVerdict::Off
        );
    }

    #[test]
    fn an_accepting_default_lets_unlisted_ports_in() {
        let chain = nft_input(
            "table ip f {\n chain input {\n type filter hook input priority 0; policy accept;\n tcp dport 23 drop\n }\n}",
        );
        let fw = LinuxFirewall::new(None, Some(chain));
        assert_eq!(
            fw.verdict(&listener(NetProto::Tcp, 80)),
            FirewallVerdict::DefaultAllow
        );
        assert!(matches!(
            fw.verdict(&listener(NetProto::Tcp, 23)),
            FirewallVerdict::Blocked { .. }
        ));
    }
}
