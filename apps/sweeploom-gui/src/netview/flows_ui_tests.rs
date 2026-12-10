//! The Flows tab as the user meets it: a click selects, a double-click or
//! Enter opens the Inspector, the process name is a visible link, the newest
//! flow comes first and listeners stay out until asked for.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{Event, Key, Modifiers, Pos2};
use sweeploom_core::ProcessKey;

use super::ctx::NetCtx;
use super::fixtures;
use super::flow_filter::Needles;
use super::flow_last::{self, LastKind};
use super::flow_rows::{FlowCol, FlowSort, Query, build};
use super::flows_probe::{cell, rows};
use super::map_click_tests::Window;
use super::service_names;
use crate::top_tabs::NetView;

const TABLE: &str = "flows-screen";

fn query(listeners: bool) -> Query {
    Query {
        filter: String::new(),
        loopback: true,
        closed: true,
        listeners,
        sort: FlowSort::default(),
    }
}

fn history(bytes: bool) -> super::FlowHistory {
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    fixtures::history_at(&fixtures::owners(), bytes, at)
}

fn enter() -> Event {
    Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// A window on Flows, and the cells of its third row.
fn flows() -> (Window, super::FlowKey, Vec<(FlowCol, eframe::egui::Rect)>) {
    let window = Window::on(NetView::Flows);
    let mut all = rows(&window.ctx, TABLE);
    assert!(all.len() > 3, "the table drew its rows");
    let (key, cells) = all.remove(2);
    (window, key, cells)
}

#[test]
fn a_single_click_selects_the_row_and_fills_the_panel_without_opening_anything() {
    let (mut window, key, cells) = flows();
    let text = window.frame(Vec::new(), Modifiers::NONE);
    assert!(text.contains("Click a flow to see its timeline"), "{text}");
    assert!(text.contains("press Enter"), "{text}");
    window.click(cell(&cells, FlowCol::Remote).center(), Modifiers::NONE);
    assert_eq!(window.app.net.ui.selected, Some(key));
    assert!(!window.app.inspect.is_open(), "a click only selects");
    let text = window.frame(Vec::new(), Modifiers::NONE);
    assert!(text.contains("Copy 5-tuple"), "{text}");
    assert!(
        text.contains("Open in Inspector"),
        "an explicit button: {text}"
    );
    assert!(!text.contains("Click a flow"), "{text}");
}

#[test]
fn a_double_click_or_enter_opens_the_inspector_on_the_flow() {
    let (mut window, key, cells) = flows();
    let at = cell(&cells, FlowCol::Remote).center();
    window.clicks(at, Modifiers::NONE, 2);
    window.frame(Vec::new(), Modifiers::NONE);
    assert!(window.app.inspect.is_open(), "double-click opens");
    assert_eq!(window.app.net.ui.selected, Some(key));

    let (mut window, _, cells) = flows();
    window.click(cell(&cells, FlowCol::Remote).center(), Modifiers::NONE);
    assert!(!window.app.inspect.is_open());
    window.frame(vec![enter()], Modifiers::NONE);
    window.frame(Vec::new(), Modifiers::NONE);
    assert!(
        window.app.inspect.is_open(),
        "Enter opens the selected flow"
    );
}

#[test]
fn the_process_name_is_a_link_with_a_tooltip_and_a_click_opens_the_inspector() {
    let (mut window, _, cells) = flows();
    let area = cell(&cells, FlowCol::Process);
    let at = Pos2::new(area.left() + 48.0, area.center().y);
    window.frame(vec![Event::PointerMoved(at)], Modifiers::NONE);
    let text = window.frame(Vec::new(), Modifiers::NONE);
    assert!(text.contains("Open in Inspector"), "{text}");
    assert!(
        text.contains("pid "),
        "the tooltip has the full name and pid: {text}"
    );
    window.click(at, Modifiers::NONE);
    window.frame(Vec::new(), Modifiers::NONE);
    assert!(window.app.inspect.is_open());
}

#[test]
fn listeners_are_hidden_until_asked_for_and_the_counts_still_say_so() {
    let history = history(false);
    let net = NetCtx::new(&history, None, None);
    let hidden = build(&net, &query(false));
    let shown = build(&net, &query(true));
    assert!(hidden.rows.iter().all(|row| row.key.remote.is_some()));
    assert_eq!(hidden.rows.len() + 3, shown.rows.len());
    assert_eq!(hidden.summary.listening, 3);
    assert_eq!(shown.summary, hidden.summary);
}

#[test]
fn the_flow_with_the_latest_activity_comes_first() {
    for bytes in [false, true] {
        let history = history(bytes);
        let net = NetCtx::new(&history, None, None);
        let set = build(&net, &query(false));
        let key = |r: &super::flow_rows::FlowRow| (r.last.at, r.first_seen, r.no);
        assert!(
            set.rows
                .windows(2)
                .all(|pair| key(&pair[0]) >= key(&pair[1]))
        );
        let kinds: Vec<LastKind> = set.rows.iter().map(|row| row.last.kind).collect();
        assert!(kinds.contains(&LastKind::Closed));
        assert!(kinds.contains(if bytes {
            &LastKind::Traffic
        } else {
            &LastKind::Open
        }));
    }
}

#[test]
fn last_active_reads_now_seconds_minutes_and_hours_and_hovers_with_clock_times() {
    let sample = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let at = |secs: u64| flow_last::Last {
        at: sample - Duration::from_secs(secs),
        kind: LastKind::Traffic,
    };
    for (secs, wanted) in [(0, "now"), (4, "4 s"), (125, "2 m"), (7300, "2 h")] {
        assert_eq!(flow_last::text(&at(secs), sample), wanted);
    }
    // A time in the future (clock skew) never reads negative.
    assert_eq!(
        flow_last::text(&at(0), sample - Duration::from_secs(9)),
        "now"
    );
    let tip = flow_last::tip(&at(4), sample - Duration::from_secs(90), false);
    assert!(
        tip.contains("Last traffic at ") && tip.contains("First seen at "),
        "{tip}"
    );
    let early: SystemTime = sample;
    assert!(flow_last::tip(&at(4), early, true).contains("before SweepLoom started"));
}

#[test]
fn svchost_rows_name_their_hosted_services_and_the_filter_finds_them() {
    let key = ProcessKey {
        pid: 4321,
        started_at_unix_ms: 1_700_000_000_000,
    };
    let owners = vec![(key, "svchost.exe".to_owned())];
    service_names::FAKE.with(|fake| {
        fake.borrow_mut().insert(4321, vec!["Dnscache".to_owned()]);
    });
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let history = fixtures::history_at(&owners, false, at);
    let net = NetCtx::new(&history, None, None);
    let set = build(&net, &query(false));
    let row = set.rows.first().expect("a flow");
    assert_eq!(row.hosted, vec!["Dnscache".to_owned()]);
    assert_eq!(
        service_names::display(&row.process, &row.hosted),
        "svchost \u{00b7} Dnscache"
    );
    assert!(Needles::parse("dnscache").matches(row));
    assert_eq!(service_names::display("node.exe", &[]), "node.exe");
    let many = ["BITS", "Schedule", "Themes"].map(str::to_owned);
    assert_eq!(
        service_names::display("svchost.exe", &many),
        "svchost \u{00b7} BITS +2"
    );
    assert!(service_names::listing(&many).is_some_and(|text| text.contains("Themes")));
}
