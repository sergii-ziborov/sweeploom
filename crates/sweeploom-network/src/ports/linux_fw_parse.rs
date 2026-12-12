//! Parsers for the text of ufw and nftables rules. Pure functions: they run on
//! any platform, the files and commands that feed them are Linux only.

use std::net::IpAddr;

use sweeploom_core::NetProto;

use super::scope::{Scope, scope_of};

/// One inbound rule that names a destination port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    /// `None` for both TCP and UDP.
    pub proto: Option<NetProto>,
    /// Inclusive port ranges.
    pub ports: Vec<(u16, u16)>,
    pub allow: bool,
    /// Only a private source network is admitted.
    pub local: bool,
    /// The rule as a person would say it.
    pub text: String,
}

/// An input chain: its default and its port rules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Chain {
    pub policy_drop: bool,
    pub rules: Vec<Rule>,
}

fn proto_of(word: &str) -> Option<NetProto> {
    match word {
        "tcp" => Some(NetProto::Tcp),
        "udp" => Some(NetProto::Udp),
        _ => None,
    }
}

fn range_of(word: &str, sep: char) -> Option<(u16, u16)> {
    match word.split_once(sep) {
        Some((from, to)) => from.parse().ok().zip(to.parse().ok()),
        None => word.parse().ok().map(|port| (port, port)),
    }
}

/// A source that is a private network; `any` and public sources are not.
fn local_source(text: &str) -> bool {
    let start = text.split('/').next().unwrap_or(text);
    start
        .parse::<IpAddr>()
        .is_ok_and(|ip| scope_of(ip) == Scope::Lan)
}

/// `ENABLED=yes` in `/etc/ufw/ufw.conf`.
pub(crate) fn ufw_enabled(text: &str) -> Option<bool> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| line.strip_prefix("ENABLED="))
        .map(|value| value.trim().eq_ignore_ascii_case("yes"))
}

/// `DEFAULT_INPUT_POLICY="DROP"` in `/etc/default/ufw`: true when inbound is
/// not accepted by default. ufw's own default is to drop.
pub(crate) fn ufw_default_block(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| line.strip_prefix("DEFAULT_INPUT_POLICY="))
        .is_none_or(|value| !value.trim_matches('"').eq_ignore_ascii_case("accept"))
}

/// The `### tuple ###` lines of `user.rules` / `user6.rules`:
/// `### tuple ### allow tcp 22 0.0.0.0/0 any 0.0.0.0/0 in`.
pub(crate) fn ufw_rules(text: &str) -> Vec<Rule> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("### tuple ###"))
        .filter_map(|tuple| {
            let words: Vec<&str> = tuple.split_whitespace().collect();
            let [action, proto, ports, _, _, source, direction, ..] = words[..] else {
                return None;
            };
            // `in_eth0` is the same rule bound to one interface.
            if direction != "in" && !direction.starts_with("in_") {
                return None;
            }
            let allow = matches!(action, "allow" | "limit");
            if !allow && !matches!(action, "deny" | "reject") {
                return None;
            }
            let any_source = matches!(source, "0.0.0.0/0" | "::/0");
            let proto = proto_of(proto);
            let ranges: Vec<_> = ports
                .split(',')
                .filter_map(|part| range_of(part, ':'))
                .collect();
            if ranges.is_empty() {
                return None;
            }
            let name = match proto {
                Some(NetProto::Tcp) => "tcp",
                Some(NetProto::Udp) => "udp",
                None => "any",
            };
            Some(Rule {
                proto,
                ports: ranges,
                allow,
                local: !any_source && local_source(source),
                text: format!("ufw {action} {name} {ports}"),
            })
        })
        .collect()
}

/// The input chains of `nft list ruleset`, merged. `None` when none is found.
pub(crate) fn nft_input(text: &str) -> Option<Chain> {
    let mut chain = Chain::default();
    let (mut found, mut open, mut input) = (false, false, false);
    let mut block: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with("chain ") && line.ends_with('{') {
            (open, input) = (true, false);
            block.clear();
        } else if open && line == "}" {
            if input {
                found = true;
                chain.rules.extend(block.iter().filter_map(|l| nft_rule(l)));
            }
            open = false;
        } else if open {
            if line.contains("hook input") {
                input = true;
                chain.policy_drop |= line.contains("policy drop");
            }
            block.push(line);
        }
    }
    found.then_some(chain)
}

/// `tcp dport 22 accept`, `ip saddr 10.0.0.0/8 udp dport { 53, 67-68 } accept`.
fn nft_rule(line: &str) -> Option<Rule> {
    let words: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    let at = words.iter().position(|w| *w == "dport")?;
    let proto = words.get(at.checked_sub(1)?).and_then(|w| proto_of(w));
    let spec = &words[at + 1..];
    let named: Vec<&str> = match spec.split_first()? {
        (&"{", set) => set.iter().take_while(|w| **w != "}").copied().collect(),
        (single, _) => vec![*single],
    };
    let ports: Vec<_> = named.iter().filter_map(|w| range_of(w, '-')).collect();
    if ports.is_empty() {
        return None;
    }
    let allow = match *words.last()? {
        "accept" => true,
        "drop" | "reject" => false,
        _ => return None,
    };
    let local = words
        .iter()
        .position(|w| *w == "saddr")
        .and_then(|i| words.get(i + 1))
        .is_some_and(|source| local_source(source.trim_start_matches('{')));
    Some(Rule {
        proto,
        ports,
        allow,
        local,
        text: format!("nftables: {line}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UFW: &str = "\
*filter
:ufw-user-input - [0:0]
### RULES ###

### tuple ### allow tcp 22 0.0.0.0/0 any 0.0.0.0/0 in
-A ufw-user-input -p tcp --dport 22 -j ACCEPT

### tuple ### allow tcp 8000:8010 0.0.0.0/0 any 192.168.1.0/24 in
### tuple ### deny udp 5353 0.0.0.0/0 any 0.0.0.0/0 in
### tuple ### allow any 80,443 0.0.0.0/0 any 0.0.0.0/0 in_eth0
### tuple ### allow tcp 9 0.0.0.0/0 any 0.0.0.0/0 out
### tuple ### limit tcp 2222 0.0.0.0/0 any 0.0.0.0/0 in comment=c3No
COMMIT
";

    #[test]
    fn ufw_tuples_become_rules() {
        let rules = ufw_rules(UFW);
        assert_eq!(rules.len(), 5, "{rules:?}");
        assert_eq!(rules[0].ports, vec![(22, 22)]);
        assert!(rules[0].allow && !rules[0].local);
        assert_eq!(rules[1].ports, vec![(8000, 8010)]);
        assert!(rules[1].local);
        assert!(!rules[2].allow);
        assert_eq!(rules[2].proto, Some(NetProto::Udp));
        assert_eq!(rules[3].ports, vec![(80, 80), (443, 443)]);
        assert_eq!(rules[3].proto, None);
        assert_eq!(rules[4].ports, vec![(2222, 2222)]);
        assert_eq!(rules[0].text, "ufw allow tcp 22");
    }

    #[test]
    fn ufw_switches() {
        assert_eq!(ufw_enabled("# c\nENABLED=yes\nLOGLEVEL=low"), Some(true));
        assert_eq!(ufw_enabled("ENABLED=no"), Some(false));
        assert_eq!(ufw_enabled("# ENABLED=yes"), None);
        assert!(ufw_default_block("DEFAULT_INPUT_POLICY=\"DROP\""));
        assert!(!ufw_default_block("DEFAULT_INPUT_POLICY=\"ACCEPT\""));
        assert!(ufw_default_block("IPV6=yes"));
    }

    const NFT: &str = "\
table inet filter {
\tchain input {
\t\ttype filter hook input priority filter; policy drop;
\t\tiif \"lo\" accept
\t\tct state established,related accept
\t\ttcp dport 22 accept
\t\tip saddr 192.168.0.0/16 tcp dport { 80, 8000-8010 } accept
\t\tudp dport 5353 drop
\t}
\tchain forward {
\t\ttype filter hook forward priority filter; policy drop;
\t\ttcp dport 9999 accept
\t}
}
";

    #[test]
    fn nft_input_chain_is_found_and_forward_ignored() {
        let chain = nft_input(NFT).expect("an input chain");
        assert!(chain.policy_drop);
        assert_eq!(chain.rules.len(), 3, "{:?}", chain.rules);
        assert_eq!(chain.rules[0].ports, vec![(22, 22)]);
        assert_eq!(chain.rules[1].ports, vec![(80, 80), (8000, 8010)]);
        assert!(chain.rules[1].local);
        assert!(!chain.rules[2].allow);
        assert!(
            chain
                .rules
                .iter()
                .all(|rule| rule.ports != vec![(9999, 9999)])
        );
    }

    #[test]
    fn no_input_chain_and_policy_accept() {
        assert!(nft_input("").is_none());
        assert!(
            nft_input(
                "table ip nat {\n chain post {\n type nat hook postrouting priority 100;\n }\n}"
            )
            .is_none()
        );
        let open = "table ip f {\n chain input {\n type filter hook input priority 0; policy accept;\n }\n}";
        let chain = nft_input(open).expect("empty input chain");
        assert!(!chain.policy_drop && chain.rules.is_empty());
    }
}
