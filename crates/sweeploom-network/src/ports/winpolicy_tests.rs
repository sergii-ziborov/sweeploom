use std::path::Path;

use sweeploom_core::NetProto;

use super::*;
use crate::ports::winrule::{WinRule, parse_rule};

pub(super) fn env(name: &str) -> Option<String> {
    match name.to_ascii_lowercase().as_str() {
        "systemroot" => Some(r"C:\Windows".to_owned()),
        "programfiles" => Some(r"C:\Program Files".to_owned()),
        _ => None,
    }
}

pub(super) fn rule(text: &str) -> WinRule {
    parse_rule(text, &env).expect("a valid rule")
}

pub(super) fn tcp<'a>(port: u16, exe: Option<&'a Path>, services: &'a [String]) -> Listener<'a> {
    Listener {
        proto: NetProto::Tcp,
        port,
        pid: 100,
        process: "app.exe",
        exe,
        services,
    }
}

/// The kernel's own listener: pid 4, no image path.
pub(super) fn system(port: u16) -> Listener<'static> {
    Listener {
        pid: 4,
        process: "System",
        ..tcp(port, None, &[])
    }
}

pub(super) const ON: Profile = Profile {
    enabled: true,
    block_inbound: true,
};

pub(super) fn policy(rules: &[&str]) -> WinPolicy {
    WinPolicy::new(rules.iter().map(|text| rule(text)).collect(), [ON; 3])
}

pub(super) const NODE: &str = r"v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Public|App=C:\Program Files\nodejs\node.exe|Name=Node.js JavaScript Runtime|";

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
    // Without the program's path an app rule can neither allow nor deny it.
    assert!(matches!(
        policy.verdict(&tcp(3000, None, &[])),
        FirewallVerdict::Unknown(_)
    ));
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
    // The most exposed profile is reported: one that lets traffic in by
    // default is not hidden by another that blocks it.
    let mixed = WinPolicy::new(vec![], [ON, open, ON]);
    assert_eq!(
        mixed.verdict(&tcp(80, None, &[])),
        FirewallVerdict::DefaultAllow
    );
    let blocking = WinPolicy::new(vec![], [ON; 3]);
    assert_eq!(
        blocking.verdict(&tcp(80, None, &[])),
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
