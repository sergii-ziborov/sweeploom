use std::path::Path;

use super::*;

fn env(name: &str) -> Option<String> {
    match name.to_ascii_lowercase().as_str() {
        "systemroot" => Some(r"C:\Windows".to_owned()),
        "programfiles" => Some(r"C:\Program Files".to_owned()),
        _ => None,
    }
}

fn rule(text: &str) -> WinRule {
    parse_rule(text, &env).expect("a valid rule")
}

fn tcp<'a>(port: u16, exe: Option<&'a Path>, services: &'a [String]) -> Listener<'a> {
    Listener {
        proto: NetProto::Tcp,
        port,
        exe,
        services,
    }
}

const ON: Profile = Profile {
    enabled: true,
    block_inbound: true,
};

fn policy(rules: &[&str]) -> WinPolicy {
    WinPolicy::new(rules.iter().map(|text| rule(text)).collect(), [ON; 3])
}

const NODE: &str = r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Public|App=C:\Program Files\nodejs\node.exe|Name=Node.js JavaScript Runtime|";

#[test]
fn a_rule_text_is_read_field_by_field() {
    let parsed = rule(
        r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=17|LPort=5353|App=%SystemRoot%\system32\svchost.exe|Svc=Dnscache|Name=@%SystemRoot%\system32\firewallapi.dll,-37302|Profile=Private|Profile=Public|RA4=LocalSubnet|",
    );
    assert!(parsed.allow && parsed.inbound && parsed.active);
    assert_eq!(parsed.proto, Some(17));
    assert_eq!(parsed.ports, vec![(5353, 5353)]);
    assert!(!parsed.any_port);
    assert_eq!(
        parsed.app.as_deref(),
        Some(r"c:\windows\system32\svchost.exe")
    );
    assert_eq!(parsed.service.as_deref(), Some("dnscache"));
    assert_eq!(parsed.profiles, PRIVATE | PUBLIC);
    assert_eq!(parsed.remote, Remote::Local);
}

#[test]
fn port_lists_ranges_and_keywords() {
    let parsed = rule("v2.31|Action=Block|Active=TRUE|Dir=In|LPort=80,8000-8010,RPC|");
    assert_eq!(parsed.ports, vec![(80, 80), (8000, 8010)]);
    let keyword = rule("v2.31|Action=Allow|Active=TRUE|Dir=In|LPort=RPC-EPMap|");
    assert!(!keyword.any_port && keyword.ports.is_empty());
    let none = rule("v2.31|Action=Allow|Active=TRUE|Dir=In|");
    assert!(none.any_port);
}

#[test]
fn malformed_text_and_other_actions_are_dropped() {
    assert!(parse_rule("", &env).is_none());
    assert!(parse_rule("garbage with no fields", &env).is_none());
    assert!(parse_rule("v2.31|Action=Bypass|Active=TRUE|Dir=In|", &env).is_none());
}

#[test]
fn remote_scopes() {
    let remote =
        |ra: &str| rule(&format!("v2.31|Action=Allow|Active=TRUE|Dir=In|RA4={ra}|")).remote;
    assert_eq!(remote("LocalSubnet"), Remote::Local);
    assert_eq!(remote("192.168.1.0/255.255.255.0"), Remote::Local);
    assert_eq!(remote("10.0.0.1-10.0.0.9"), Remote::Local);
    assert_eq!(remote("8.8.8.8"), Remote::Custom);
    assert_eq!(remote("LocalSubnet,8.8.8.8"), Remote::Custom);
    assert_eq!(remote("Any"), Remote::Any);
    assert_eq!(
        rule("v2.31|Action=Allow|Active=TRUE|Dir=In|").remote,
        Remote::Any
    );
}

#[test]
fn environment_variables_expand_and_unknown_ones_stay() {
    assert_eq!(expand(r"%SystemRoot%\a", &env), r"C:\Windows\a");
    assert_eq!(expand(r"%nope%\a", &env), r"%nope%\a");
    assert_eq!(expand("100% sure", &env), "100% sure");
    assert_eq!(expand("%", &env), "%");
}

#[test]
fn a_program_rule_allows_that_program_on_any_port() {
    let policy = policy(&[NODE]);
    let node = Path::new(r"C:\Program Files\nodejs\node.exe");
    let other = Path::new(r"C:\tools\other.exe");
    assert_eq!(
        policy.verdict(&tcp(3000, Some(node), &[])),
        FirewallVerdict::Allowed {
            rule: "Node.js JavaScript Runtime".to_owned(),
            subnet_only: false
        }
    );
    // Path comparison ignores case and separator style.
    let sloppy = Path::new("c:/program files/NodeJS/node.EXE");
    assert!(matches!(
        policy.verdict(&tcp(3000, Some(sloppy), &[])),
        FirewallVerdict::Allowed { .. }
    ));
    assert_eq!(
        policy.verdict(&tcp(3000, Some(other), &[])),
        FirewallVerdict::NoAllowRule
    );
    assert_eq!(
        policy.verdict(&tcp(3000, None, &[])),
        FirewallVerdict::NoAllowRule
    );
}

#[test]
fn a_port_rule_needs_the_right_protocol_and_port() {
    let policy = policy(&[
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=3389|Name=Remote Desktop|",
    ]);
    assert!(matches!(
        policy.verdict(&tcp(3389, None, &[])),
        FirewallVerdict::Allowed { .. }
    ));
    assert_eq!(
        policy.verdict(&tcp(3390, None, &[])),
        FirewallVerdict::NoAllowRule
    );
    let udp = Listener {
        proto: NetProto::Udp,
        ..tcp(3389, None, &[])
    };
    assert_eq!(policy.verdict(&udp), FirewallVerdict::NoAllowRule);
}

#[test]
fn a_service_rule_matches_the_hosted_service() {
    let policy = policy(&[
        r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=5040|App=%SystemRoot%\system32\svchost.exe|Svc=CDPSvc|Name=@{Microsoft.Windows.Cdp?ms-resource://x}|",
    ]);
    let host = Path::new(r"C:\Windows\System32\svchost.exe");
    let hosted = vec!["CDPSvc".to_owned()];
    let other = vec!["BITS".to_owned()];
    let found = policy.verdict(&tcp(5040, Some(host), &hosted));
    assert_eq!(
        found,
        FirewallVerdict::Allowed {
            rule: "built-in rule for svchost.exe".to_owned(),
            subnet_only: false
        }
    );
    assert_eq!(
        policy.verdict(&tcp(5040, Some(host), &other)),
        FirewallVerdict::NoAllowRule
    );
}

#[test]
fn a_block_rule_wins_over_an_allow_rule() {
    let policy = policy(&[
        NODE,
        r"v2.31|Action=Block|Active=TRUE|Dir=In|Protocol=6|LPort=3000|Name=No dev port|",
    ]);
    let node = Path::new(r"C:\Program Files\nodejs\node.exe");
    assert_eq!(
        policy.verdict(&tcp(3000, Some(node), &[])),
        FirewallVerdict::Blocked {
            rule: "No dev port".to_owned()
        }
    );
    assert!(matches!(
        policy.verdict(&tcp(3001, Some(node), &[])),
        FirewallVerdict::Allowed { .. }
    ));
}

#[test]
fn inactive_outbound_and_other_profile_rules_do_not_count() {
    let outbound = "v2.31|Action=Allow|Active=TRUE|Dir=Out|Protocol=6|LPort=80|Name=Out|";
    let inactive = "v2.31|Action=Allow|Active=FALSE|Dir=In|Protocol=6|LPort=80|Name=Off|";
    assert_eq!(
        policy(&[outbound, inactive]).verdict(&tcp(80, None, &[])),
        FirewallVerdict::NoAllowRule
    );
    let domain_only =
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=80|Profile=Domain|Name=Dom|";
    let off = Profile {
        enabled: false,
        block_inbound: true,
    };
    let rules = vec![rule(domain_only)];
    let without_domain = WinPolicy::new(rules.clone(), [off, ON, ON]);
    assert_eq!(
        without_domain.verdict(&tcp(80, None, &[])),
        FirewallVerdict::NoAllowRule
    );
    let with_domain = WinPolicy::new(rules, [ON, ON, ON]);
    assert!(matches!(
        with_domain.verdict(&tcp(80, None, &[])),
        FirewallVerdict::Allowed { .. }
    ));
}

#[test]
fn switched_off_and_default_allow_profiles() {
    let off = Profile {
        enabled: false,
        block_inbound: true,
    };
    let everything_off = WinPolicy::new(vec![], [off; 3]);
    assert_eq!(
        everything_off.verdict(&tcp(80, None, &[])),
        FirewallVerdict::Off
    );
    let open = Profile {
        enabled: true,
        block_inbound: false,
    };
    let default_allow = WinPolicy::new(vec![], [open; 3]);
    assert_eq!(
        default_allow.verdict(&tcp(80, None, &[])),
        FirewallVerdict::DefaultAllow
    );
    // One blocking profile is enough to call the default a block.
    let mixed = WinPolicy::new(vec![], [open, ON, open]);
    assert_eq!(
        mixed.verdict(&tcp(80, None, &[])),
        FirewallVerdict::NoAllowRule
    );
}

#[test]
fn the_broadest_allow_rule_is_the_one_named() {
    let policy = policy(&[
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=80|RA4=LocalSubnet|Name=Subnet|",
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=80|Name=Everyone|",
    ]);
    assert_eq!(
        policy.verdict(&tcp(80, None, &[])),
        FirewallVerdict::Allowed {
            rule: "Everyone".to_owned(),
            subnet_only: false
        }
    );
    let only_subnet = self::policy(&[
        "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=80|RA4=LocalSubnet|Name=Subnet|",
    ]);
    assert!(matches!(
        only_subnet.verdict(&tcp(80, None, &[])),
        FirewallVerdict::Allowed {
            subnet_only: true,
            ..
        }
    ));
}
