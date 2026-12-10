//! Facts and words of the node modal.

use std::time::{Duration, UNIX_EPOCH};

use sweeploom_core::{NetProto, ProcessKey};
use sweeploom_network::NameSource;

use super::ctx::NetCtx;
use super::fixtures;
use super::node::NodeRef;
use super::node_facts::{self, NodeFacts};
use super::node_text;
fn history(bytes: bool) -> (super::FlowHistory, Vec<(ProcessKey, String)>) {
    let owners: Vec<_> = (0..3)
        .map(|i| {
            let key = ProcessKey {
                pid: 2000 + i,
                started_at_unix_ms: 1,
            };
            (key, "chrome.exe".to_owned())
        })
        .collect();
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    (fixtures::history_at(&owners, bytes, at), owners)
}

fn chrome(owners: &[(ProcessKey, String)]) -> NodeRef {
    NodeRef::App {
        name: "chrome.exe".to_owned(),
        rep: owners[0].0,
    }
}

#[test]
fn facts_count_every_process_of_an_app_and_read_the_window() {
    let (history, owners) = history(false);
    let ctx = NetCtx::new(&history, None, None);
    let node = chrome(&owners);
    let f = node_facts::facts(&ctx, &node, true);
    assert_eq!(f.members.len(), 3, "all three processes count");
    let expected = history.iter().filter(|r| r.key.remote.is_some()).count();
    assert_eq!(f.seen(), expected);
    assert_eq!(f.apps, vec![("chrome.exe".to_owned(), expected)]);
    assert!(f.first_seen.is_some() && f.first_seen <= f.last_seen);
    assert!(!f.addresses.is_empty());
    assert_eq!(f.flows.len(), expected.min(200));
    assert_eq!((f.rx, f.tx), (None, None), "no bytes without counters");
    assert!(node_facts::facts(&ctx, &node, false).seen() < f.seen());
    let (history, owners) = self::history(true);
    let ctx = NetCtx::new(&history, None, None);
    let f = node_facts::facts(&ctx, &chrome(&owners), true);
    assert!(f.rx.is_some() && f.tx.is_some());
}

#[test]
fn facts_of_a_destination_list_its_addresses_and_name_source() {
    let (history, _) = history(false);
    let ctx = NetCtx::new(&history, None, None);
    let node = NodeRef::Dest {
        group: "github.com".to_owned(),
    };
    let f = node_facts::facts(&ctx, &node, true);
    assert_eq!(f.addresses.len(), 2);
    assert!(f.source.is_some());
    let rows = super::node_rows::rows(&node, &f, history.now());
    assert!(rows.iter().any(|row| row.label == "Addresses"));
    assert!(
        rows.iter()
            .any(|row| row.label == "Traffic" && row.value == "Needs admin rights")
    );
}

#[test]
fn every_service_label_has_its_own_sentence() {
    use NetProto::{Tcp, Udp};
    let known: [(NetProto, u16); 22] = [
        (Tcp, 0),
        (Tcp, 80),
        (Tcp, 443),
        (Tcp, 8080),
        (Tcp, 8443),
        (Tcp, 853),
        (Tcp, 22),
        (Tcp, 3389),
        (Tcp, 5432),
        (Tcp, 3306),
        (Tcp, 6379),
        (Tcp, 27017),
        (Tcp, 9418),
        (Tcp, 993),
        (Tcp, 587),
        (Tcp, 5228),
        (Udp, 53),
        (Udp, 443),
        (Udp, 5353),
        (Udp, 123),
        (Udp, 1900),
        (Udp, 3478),
    ];
    for (proto, port) in known {
        let label = super::domain::service(proto, port);
        assert!(node_text::known_service(&label).is_some(), "{label}");
    }
    let node = NodeRef::Service {
        label: "tcp/8443".to_owned(),
    };
    let text = node_text::what_this_is(&node, &NodeFacts::default());
    assert_eq!(
        text,
        "Port 8443 has no well-known meaning; the app chose it."
    );
}

#[test]
fn destinations_say_where_their_name_came_from() {
    let say = |source: Option<NameSource>, addresses: &[&str], org| {
        let facts = NodeFacts {
            source,
            org,
            addresses: addresses.iter().map(|a| a.parse().unwrap()).collect(),
            ..NodeFacts::default()
        };
        let node = NodeRef::Dest {
            group: "x".to_owned(),
        };
        node_text::what_this_is(&node, &facts)
    };
    let local = Some(NameSource::Local);
    assert!(say(local, &["127.0.0.1"], None).contains("Nothing leaves the machine"));
    assert!(say(local, &["169.254.9.9"], None).contains("local network segment"));
    assert!(say(Some(NameSource::ReverseDns), &[], None).contains("reverse DNS"));
    assert!(say(Some(NameSource::Owner), &[], Some("Apple")).contains("belongs to Apple"));
    assert!(say(Some(NameSource::Address), &[], None).contains("found no name"));
    assert_eq!(node_text::hosting_of("lb.amazonaws.com"), Some("AWS"));
    assert_eq!(node_text::hosting_of("1e100.net"), Some("Google Cloud"));
    assert_eq!(node_text::hosting_of("github.com"), None);
}
