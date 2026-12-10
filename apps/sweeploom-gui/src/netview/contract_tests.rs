//! The names Watch imports from here are frozen (spec W.6, E.4). These tests
//! fail to compile when a signature changes.

use std::net::SocketAddr;

use sweeploom_core::NetProto;
use sweeploom_network::NameSource;

use super::*;

#[test]
fn the_watch_reexports_keep_their_signatures() {
    let _: fn(&str) -> String = dest_group;
    let _: fn(NetProto, u16) -> String = service;
    let _: fn(&SocketAddr, Option<&SocketAddr>, bool) -> u16 = service_port;
    let _: fn(&SocketAddr) -> NameSource = name_source;
    let _: fn(&SocketAddr) -> bool = is_loopback;
    let _: fn(&FlowRecord) -> bool = is_loopback_flow;
}

#[test]
fn the_re_exported_helpers_still_work() {
    let local: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    assert!(is_loopback(&local));
    assert_eq!(service_port(&local, None, true), 50000);
    assert_eq!(service(NetProto::Tcp, 443), "HTTPS");
}

#[test]
fn a_modal_starts_without_a_node() {
    assert!(ModalNet::default().node.is_none());
    assert!(NetScreen::default().ui.node.is_none());
    assert_eq!(NodeTab::default(), NodeTab::Details);
}
