use std::time::{Duration, UNIX_EPOCH};

use sweeploom_network::WinPolicy;

use super::*;

fn input(pid: u32, process: &str, addr: &str, proto: NetProto, port: u16) -> Input {
    Input {
        owner: ProcessKey::new(
            pid,
            Some(UNIX_EPOCH + Duration::from_secs(1_000 + u64::from(pid))),
        ),
        pid,
        process: process.to_owned(),
        exe: None,
        class: ProcessSafetyClass::UserApp,
        services: Vec::new(),
        proto,
        addr: addr.parse().expect("a test address"),
        port,
        first_seen: UNIX_EPOCH + Duration::from_secs(1_000 + u64::from(pid)),
        preexisting: false,
        connections: 0,
    }
}

fn tcp(pid: u32, addr: &str, port: u16) -> Input {
    input(pid, "app.exe", addr, NetProto::Tcp, port)
}

fn firewall(rules: &[&str]) -> Firewall {
    Firewall::Windows(WinPolicy::from_rules(rules))
}

const WEB: &str = "v2.31|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=8080|Name=Web|";

#[test]
fn ipv4_and_ipv6_of_one_service_are_one_port() {
    let inputs = [tcp(7, "0.0.0.0", 8080), tcp(7, "::", 8080)];
    let rows = build(&inputs, &firewall(&[WEB]));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].binds.len(), 2);
    assert_eq!(rows[0].bind_text(), "0.0.0.0 + ::");
    assert_eq!(rows[0].scope(), Scope::AllInterfaces);
}

#[test]
fn another_process_or_scope_or_protocol_is_another_row() {
    let inputs = [
        tcp(7, "0.0.0.0", 8080),
        tcp(8, "0.0.0.0", 8080),
        tcp(7, "127.0.0.1", 8080),
        input(7, "app.exe", "0.0.0.0", NetProto::Udp, 8080),
    ];
    assert_eq!(build(&inputs, &firewall(&[])).len(), 4);
}

#[test]
fn a_loopback_port_is_local_and_an_open_one_may_reach_the_internet() {
    let inputs = [tcp(1, "127.0.0.1", 8080), tcp(2, "0.0.0.0", 8080)];
    let rows = build(&inputs, &firewall(&[WEB]));
    let by_pid = |pid| rows.iter().find(|row| row.pid == pid).expect("row");
    assert_eq!(by_pid(1).exposure(), Exposure::LocalOnly);
    assert_eq!(by_pid(2).exposure(), Exposure::Internet);
    assert!(matches!(
        by_pid(2).verdict,
        FirewallVerdict::Allowed {
            subnet_only: false,
            ..
        }
    ));
}

#[test]
fn a_firewall_with_no_rule_keeps_an_open_bind_local() {
    let rows = build(&[tcp(3, "0.0.0.0", 9999)], &firewall(&[]));
    assert_eq!(rows[0].verdict, FirewallVerdict::NoAllowRule);
    assert_eq!(rows[0].exposure(), Exposure::LocalOnly);
    assert!(
        rows[0]
            .assessment
            .reasons
            .iter()
            .any(|text| text.contains("blocked by default"))
    );
}

#[test]
fn while_the_firewall_loads_the_cautious_reading_is_kept() {
    let rows = build(&[tcp(3, "0.0.0.0", 9999)], &Firewall::Loading);
    assert!(matches!(rows[0].verdict, FirewallVerdict::Unknown(_)));
    assert_eq!(rows[0].exposure(), Exposure::Internet);
}

#[test]
fn the_first_seen_is_the_earliest_and_preexisting_needs_all() {
    let mut early = tcp(7, "0.0.0.0", 80);
    early.first_seen = UNIX_EPOCH + Duration::from_secs(10);
    early.preexisting = true;
    let late = tcp(7, "::", 80);
    let rows = build(&[late, early], &Firewall::Loading);
    assert_eq!(rows[0].first_seen, UNIX_EPOCH + Duration::from_secs(10));
    assert!(!rows[0].preexisting);
}

#[test]
fn svchost_is_named_by_its_services_and_ports_by_their_usual_service() {
    let mut host = input(4, "svchost.exe", "0.0.0.0", NetProto::Tcp, 135);
    host.services = vec!["RpcSs".to_owned()];
    let rows = build(&[host], &Firewall::Loading);
    assert_eq!(rows[0].shown, "svchost \u{00b7} RpcSs");
    assert_eq!(rows[0].known, Some("RPC endpoint mapper"));
    assert_eq!(rows[0].services, ["RpcSs"]);
}

#[test]
fn the_default_order_puts_the_most_exposed_first_then_by_port() {
    let inputs = [
        tcp(1, "127.0.0.1", 80),
        tcp(2, "0.0.0.0", 9000),
        tcp(3, "192.168.1.5", 22),
        tcp(4, "0.0.0.0", 8000),
    ];
    let rows = build(&inputs, &Firewall::Loading);
    let order: Vec<(u16, Exposure)> = rows
        .iter()
        .map(|row| (row.port(), row.exposure()))
        .collect();
    assert_eq!(
        order,
        [
            (8000, Exposure::Internet),
            (9000, Exposure::Internet),
            (22, Exposure::Lan),
            (80, Exposure::LocalOnly),
        ]
    );
}

#[test]
fn every_column_sorts_both_ways_and_ties_stay_stable() {
    let inputs = [
        tcp(1, "127.0.0.1", 443),
        tcp(2, "0.0.0.0", 22),
        tcp(3, "10.0.0.2", 5000),
    ];
    for col in [
        Col::Port,
        Col::Process,
        Col::Scope,
        Col::Firewall,
        Col::Exposure,
        Col::Service,
        Col::First,
    ] {
        let mut rows = build(&inputs, &Firewall::Loading);
        sort(&mut rows, SortKey { col, desc: false });
        let up: Vec<u16> = rows.iter().map(Row::port).collect();
        sort(&mut rows, SortKey { col, desc: true });
        let mut down: Vec<u16> = rows.iter().map(Row::port).collect();
        down.reverse();
        assert_eq!(up.len(), 3);
        if matches!(col, Col::Port | Col::First | Col::Scope | Col::Exposure) {
            assert_eq!(up, down, "{col:?}");
        }
    }
    let mut rows = build(&inputs, &Firewall::Loading);
    sort(
        &mut rows,
        SortKey {
            col: Col::Port,
            desc: false,
        },
    );
    assert_eq!(
        rows.iter().map(Row::port).collect::<Vec<_>>(),
        [22, 443, 5000]
    );
}

#[test]
fn filters_and_counts_follow_the_exposure() {
    let inputs = [
        tcp(1, "127.0.0.1", 80),
        tcp(2, "0.0.0.0", 9000),
        tcp(3, "192.168.1.5", 22),
    ];
    let rows = build(&inputs, &Firewall::Loading);
    assert_eq!(counts(&rows), (3, 2, 1));
    let kept = |filter: Filter| rows.iter().filter(|row| filter.keeps(row)).count();
    assert_eq!(kept(Filter::All), 3);
    assert_eq!(kept(Filter::Reachable), 2);
    assert_eq!(kept(Filter::Internet), 1);
}
