use std::time::UNIX_EPOCH;

use sweeploom_core::{NetProto, ProcessKey, ProcessSafetyClass};
use sweeploom_network::Firewall;

use super::super::row::{Input, build};
use super::*;
use crate::watch::Severity;

fn row(addr: &str, port: u16) -> Row {
    let input = Input {
        owner: ProcessKey::new(4242, Some(UNIX_EPOCH)),
        pid: 4242,
        process: "node.exe".to_owned(),
        exe: None,
        class: ProcessSafetyClass::DevServer,
        services: Vec::new(),
        proto: NetProto::Tcp,
        addr: addr.parse().expect("an address"),
        port,
        first_seen: UNIX_EPOCH,
        preexisting: false,
        connections: 0,
    };
    build(&[input], &Firewall::Loading).remove(0)
}

fn brief() -> AlertBrief {
    AlertBrief {
        id: AlertId::new("net.listen_any", "node", "tcp/8080"),
        severity: Severity::Medium,
        title: "node.exe listens on port 8080 for other machines".to_owned(),
        last_seen: UNIX_EPOCH,
    }
}

#[test]
fn an_open_alert_wins_over_the_rule_state() {
    let open = row("0.0.0.0", 8080);
    let alert = brief();
    let id = alert.id;
    assert_eq!(
        watch_state(&open, Some(alert), false),
        WatchState::Alert(
            id,
            "node.exe listens on port 8080 for other machines".to_owned()
        )
    );
}

#[test]
fn without_an_alert_the_state_follows_the_rule_and_the_scope() {
    let open = row("0.0.0.0", 8080);
    let local = row("127.0.0.1", 8080);
    assert_eq!(watch_state(&open, None, false), WatchState::RuleOff);
    assert_eq!(watch_state(&open, None, true), WatchState::Quiet);
    assert_eq!(watch_state(&local, None, true), WatchState::LocalPort);
    for state in [
        WatchState::RuleOff,
        WatchState::Quiet,
        WatchState::LocalPort,
        WatchState::UdpPort,
    ] {
        assert!(state.text().contains(RULE), "{state:?}");
    }
}

#[test]
fn a_udp_port_is_never_watched_by_a_tcp_only_rule() {
    let mut udp = row("0.0.0.0", 3389);
    udp.id.proto = NetProto::Udp;
    assert_eq!(watch_state(&udp, None, true), WatchState::UdpPort);
    assert_eq!(watch_state(&udp, None, false), WatchState::UdpPort);
}

#[test]
fn the_copy_text_names_every_bind_the_process_and_the_pid() {
    let one = row("0.0.0.0", 8080);
    assert_eq!(copy_text(&one), "tcp 0.0.0.0:8080 (node.exe, pid 4242)");
    let mut both = row("0.0.0.0", 8080);
    both.binds.push("::".parse().expect("an address"));
    assert_eq!(
        copy_text(&both),
        "tcp 0.0.0.0:8080, [::]:8080 (node.exe, pid 4242)"
    );
}

#[test]
fn service_actions_need_a_service_and_the_block_does_not() {
    let plain = row("0.0.0.0", 80);
    assert!(service_ok(Action::BlockPort, &plain));
    assert!(!service_ok(Action::StopService, &plain));
    let mut hosted = row("0.0.0.0", 80);
    hosted.services.push("Spooler".to_owned());
    assert!(service_ok(Action::DisableService, &hosted));
}
