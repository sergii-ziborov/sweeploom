//! The link modal: which connections a band owns, what it says and what its
//! footer does.

use std::time::{Duration, UNIX_EPOCH};

use eframe::egui;

use super::ctx::NetCtx;
use super::fixtures;
use super::node::{NodeAction, NodeOpen, NodeRef, NodeTab, Origin};
use super::node_apply::apply;
use super::node_facts::facts;
use super::node_link as link;
use super::node_render_tests::{key, screen_app};
use super::node_text;

fn link(dest: Option<&str>) -> NodeRef {
    NodeRef::Link {
        app: "chrome.exe".to_owned(),
        rep: Some(key()),
        single: true,
        service: "HTTPS".to_owned(),
        dest: dest.map(str::to_owned),
    }
}

fn history() -> super::FlowHistory {
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    fixtures::history_at(&fixtures::owners(), false, at)
}

#[test]
fn a_link_owns_only_its_apps_connections_over_its_service() {
    let history = history();
    let net = NetCtx::new(&history, None, None);
    let app = facts(
        &net,
        &NodeRef::App {
            name: "chrome.exe".to_owned(),
            rep: key(),
        },
        true,
    );
    let stage_one = facts(&net, &link(None), true);
    let stage_two = facts(&net, &link(Some("1e100.net")), true);
    assert!(
        stage_two.seen() > 0,
        "the fixture has chrome HTTPS to 1e100.net"
    );
    assert!(stage_two.seen() < stage_one.seen());
    assert!(
        stage_one.seen() < app.seen(),
        "DNS and loopback are not HTTPS"
    );
    assert_eq!(stage_two.dest_total, 1);
    assert_eq!(stage_one.app_total, 1);
    assert!(stage_one.dest_total > 1);
    assert!(stage_two.protos.contains("TCP"));
    // Every connection of the list belongs to the app and the destination.
    for flow in &stage_two.flows {
        let record = history.get(flow).expect("record");
        assert_eq!(record.process, "chrome.exe");
    }
}

#[test]
fn the_title_names_the_route_and_the_details_cover_the_link() {
    let history = history();
    let net = NetCtx::new(&history, None, None);
    let node = link(Some("1e100.net"));
    let f = facts(&net, &node, true);
    assert_eq!(f.title, "chrome.exe \u{203a} HTTPS \u{203a} 1e100.net");
    assert_eq!(node_text::title(&link(None)), "chrome.exe \u{203a} HTTPS");
    assert_eq!(node_text::kind(&node), "Link");
    let sub = node_text::subtitle(&node, &f);
    assert!(
        sub.contains("1 process") && sub.contains("connection"),
        "{sub}"
    );
    let words = node_text::what_this_is(&node, &f);
    assert!(
        words.contains("chrome.exe") && words.contains("1e100.net"),
        "{words}"
    );
    let rows = super::node_rows::rows(&node, &f, history.now());
    let labels: Vec<&str> = rows.iter().map(|row| row.label).collect();
    for expect in ["App", "Service", "Addresses", "Activity", "Traffic", "Seen"] {
        assert!(labels.contains(&expect), "{expect} in {labels:?}");
    }
    let service = rows.iter().find(|row| row.label == "Service").expect("row");
    assert!(service.value.contains("HTTPS") && service.value.contains("443"));
    let app = rows.iter().find(|row| row.label == "App").expect("row");
    assert!(app.value.contains("pid 1000"), "{}", app.value);
    let stage_one = facts(&net, &link(None), true);
    let rows = super::node_rows::rows(&link(None), &stage_one, history.now());
    assert!(rows.iter().any(|row| row.label == "Talks to"));
}

#[test]
fn show_in_flows_filters_to_the_link() {
    let history = history();
    let net = NetCtx::new(&history, None, None);
    let one = facts(&net, &link(None), true);
    assert_eq!(
        link::filter("chrome.exe", true, "HTTPS", None, &one),
        "pid:1000 HTTPS"
    );
    assert_eq!(
        link::filter("chrome.exe", true, "HTTPS", Some("1e100.net"), &one),
        "pid:1000 HTTPS 1e100.net"
    );
    assert_eq!(
        link::filter("Google Chrome", false, "HTTPS", None, &one),
        "\"Google Chrome\" HTTPS"
    );

    let ctx = egui::Context::default();
    let mut app = screen_app(NodeOpen::new(link(None), false, true));
    app.net.view = crate::top_tabs::NetView::Map;
    let mut open = app.net.ui.node.take().expect("open");
    let keep = apply(
        &ctx,
        &mut app,
        Origin::Screen,
        &mut open,
        vec![NodeAction::Show("pid:1000 HTTPS".to_owned())],
    );
    assert!(!keep);
    assert_eq!(app.net.view, crate::top_tabs::NetView::Flows);
    assert_eq!(app.net.ui.filter, "pid:1000 HTTPS");
}

#[test]
fn the_connections_tab_lists_the_links_flows() {
    use super::node_render_tests::frame;
    let ctx = egui::Context::default();
    let mut open = NodeOpen::new(link(Some("1e100.net")), false, true);
    open.tab = NodeTab::Connections;
    let mut app = screen_app(open);
    frame(&ctx, &mut app, Vec::new());
    let text = super::node_tests::texts(&frame(&ctx, &mut app, Vec::new()));
    // The app and the service are in the title; the table shows what varies.
    assert!(text.contains("1e100.net"), "{text}");
    assert!(text.contains("Host") && text.contains("Address"), "{text}");
    assert!(!text.contains("chrome.exe 1000"), "{text}");
}

#[test]
fn show_in_flows_lists_as_many_connections_as_the_link_modal_counted() {
    use super::flow_rows::{FlowSort, Query, build};
    let history = history();
    let net = NetCtx::new(&history, None, None);
    for dest in [None, Some("1e100.net")] {
        let node = link(dest);
        let f = facts(&net, &node, true);
        let text = link::filter("chrome.exe", true, "HTTPS", dest, &f);
        let set = build(
            &net,
            &Query {
                filter: text.clone(),
                loopback: true,
                closed: true,
                listeners: false,
                sort: FlowSort::default(),
            },
        );
        assert!(f.seen() > 0);
        assert_eq!(set.rows.len(), f.seen(), "{text}");
    }
}
