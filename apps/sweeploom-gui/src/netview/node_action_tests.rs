//! What the node modal's buttons do.

use eframe::egui;

use super::node::NodeOpen;
use super::node::{NodeAction, NodeRef, Origin};
use super::node_apply::apply;
use super::node_render_tests::{key, screen_app, service, stacked_app};
#[test]
fn an_other_member_opens_and_back_returns() {
    let other = NodeRef::Other {
        col: 2,
        label: "Other (2)".to_owned(),
        members: vec!["a.com".to_owned()],
        also: Vec::new(),
    };
    let ctx = egui::Context::default();
    let mut app = screen_app(NodeOpen::new(other.clone(), false, true));
    let member = NodeRef::Dest {
        group: "a.com".to_owned(),
    };
    let mut open = app.net.ui.node.take().expect("open");
    apply(
        &ctx,
        &mut app,
        Origin::Screen,
        &mut open,
        vec![NodeAction::Member(member.clone())],
    );
    assert_eq!(open.node, member);
    assert_eq!(open.back, Some(other.clone()));
    apply(
        &ctx,
        &mut app,
        Origin::Screen,
        &mut open,
        vec![NodeAction::Back],
    );
    assert_eq!(open.node, other);
    assert!(open.back.is_none());
}

#[test]
fn show_these_connections_sets_the_view_and_filter_on_the_screen_and_the_inspector() {
    let ctx = egui::Context::default();
    let mut app = screen_app(service());
    app.net.view = crate::top_tabs::NetView::Map;
    let mut open = app.net.ui.node.take().expect("open");
    let keep = apply(
        &ctx,
        &mut app,
        Origin::Screen,
        &mut open,
        vec![NodeAction::Show("HTTPS".to_owned())],
    );
    assert!(!keep);
    assert_eq!(app.net.view, crate::top_tabs::NetView::Flows);
    assert_eq!(app.net.ui.filter, "HTTPS");

    let mut app = stacked_app();
    let mut open = app
        .inspect
        .net_mut()
        .and_then(|net| net.node.take())
        .expect("open");
    apply(
        &ctx,
        &mut app,
        Origin::Inspector,
        &mut open,
        vec![NodeAction::Show("github.com".to_owned())],
    );
    let net = app.inspect.net().expect("inspector");
    assert_eq!(net.view, super::ModalView::Flows);
    assert_eq!(net.filter, "github.com");
}

#[test]
fn inspect_app_from_the_screen_opens_the_inspector_and_a_connection_selects_its_row() {
    let ctx = egui::Context::default();
    let mut app = screen_app(service());
    let mut open = app.net.ui.node.take().expect("open");
    apply(
        &ctx,
        &mut app,
        Origin::Screen,
        &mut open,
        vec![NodeAction::InspectApp(key())],
    );
    assert!(app.inspect.is_open());
    let flow = app.net.showcase_flow().expect("fake flows");
    let mut app = stacked_app();
    let mut open = app
        .inspect
        .net_mut()
        .and_then(|net| net.node.take())
        .expect("open");
    apply(
        &ctx,
        &mut app,
        Origin::Inspector,
        &mut open,
        vec![NodeAction::Flow(flow)],
    );
    assert_eq!(app.inspect.net().and_then(|net| net.selected), Some(flow));
}
