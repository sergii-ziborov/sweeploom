use super::*;

fn allowed(subnet_only: bool) -> FirewallVerdict {
    FirewallVerdict::Allowed {
        rule: "Test".to_owned(),
        subnet_only,
    }
}

fn exposure(scope: Scope, firewall: &FirewallVerdict) -> Exposure {
    assess(scope, firewall, NetProto::Tcp, 8080, false).exposure
}

#[test]
fn loopback_is_local_whatever_the_firewall_says() {
    for verdict in [
        allowed(false),
        FirewallVerdict::Off,
        FirewallVerdict::NoAllowRule,
    ] {
        assert_eq!(exposure(Scope::Localhost, &verdict), Exposure::LocalOnly);
    }
}

#[test]
fn a_blocking_firewall_keeps_an_all_interfaces_listener_local() {
    let blocked = FirewallVerdict::Blocked {
        rule: "Block".to_owned(),
    };
    assert_eq!(
        exposure(Scope::AllInterfaces, &FirewallVerdict::NoAllowRule),
        Exposure::LocalOnly
    );
    assert_eq!(
        exposure(Scope::AllInterfaces, &blocked),
        Exposure::LocalOnly
    );
}

#[test]
fn a_subnet_rule_makes_it_a_lan_port() {
    assert_eq!(
        exposure(Scope::AllInterfaces, &allowed(true)),
        Exposure::Lan
    );
    assert_eq!(exposure(Scope::Public, &allowed(true)), Exposure::Lan);
}

#[test]
fn an_open_all_interfaces_listener_may_reach_the_internet() {
    for verdict in [
        allowed(false),
        FirewallVerdict::Off,
        FirewallVerdict::DefaultAllow,
        FirewallVerdict::PerApp { on: true },
        FirewallVerdict::Unknown("no access".to_owned()),
    ] {
        assert_eq!(exposure(Scope::AllInterfaces, &verdict), Exposure::Internet);
    }
}

#[test]
fn a_private_bind_address_stays_on_the_lan() {
    assert_eq!(exposure(Scope::Lan, &allowed(false)), Exposure::Lan);
    assert_eq!(exposure(Scope::Lan, &FirewallVerdict::Off), Exposure::Lan);
    assert_eq!(
        exposure(Scope::Lan, &FirewallVerdict::NoAllowRule),
        Exposure::LocalOnly
    );
}

#[test]
fn reasons_say_why() {
    let open = assess(
        Scope::AllInterfaces,
        &allowed(false),
        NetProto::Tcp,
        3389,
        false,
    );
    assert_eq!(open.exposure, Exposure::Internet);
    assert!(
        open.reasons.iter().any(|r| r.contains("Test")),
        "{:?}",
        open.reasons
    );
    assert!(
        open.reasons.iter().any(|r| r.contains("remote control")),
        "{:?}",
        open.reasons
    );
    let v6 = assess(
        Scope::AllInterfaces,
        &allowed(false),
        NetProto::Tcp,
        8080,
        true,
    );
    assert!(v6.reasons.iter().any(|r| r.contains("IPv6")));
    let quiet = assess(
        Scope::Localhost,
        &FirewallVerdict::Off,
        NetProto::Udp,
        53,
        false,
    );
    assert_eq!(quiet.reasons.len(), 2);
}

#[test]
fn exposure_orders_from_local_to_internet() {
    assert!(Exposure::LocalOnly < Exposure::Lan && Exposure::Lan < Exposure::Internet);
    assert_eq!(FirewallVerdict::NoAllowRule.label(), "Blocked (no rule)");
    assert_eq!(allowed(true).label(), "Allowed (local subnet)");
    assert_eq!(
        FirewallVerdict::PerApp { on: false }.label(),
        "Firewall off"
    );
}
