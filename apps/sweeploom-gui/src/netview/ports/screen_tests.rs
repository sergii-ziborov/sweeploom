//! The Ports tab through the whole app path, on the demo machine.

use eframe::egui::Modifiers;

use super::row::{self, Filter};
use super::{act, fixtures};
use crate::netview::map_click_tests::Window;
use crate::top_tabs::NetView;

fn window() -> Window {
    let mut window = Window::on(NetView::Ports);
    window.app.net.ports.inject_fake(fixtures::fake());
    window.frame(Vec::new(), Modifiers::NONE);
    window
}

fn text(window: &mut Window) -> String {
    window.frame(Vec::new(), Modifiers::NONE);
    window.frame(Vec::new(), Modifiers::NONE)
}

#[test]
fn the_tab_lists_open_ports_with_their_verdicts() {
    let mut window = window();
    let shown = text(&mut window);
    for expected in [
        "5173",
        "Possibly Internet",
        "Local only",
        "reachable from other computers",
    ] {
        assert!(shown.contains(expected), "{expected}: {shown}");
    }
    assert!(shown.contains("Windows Firewall"), "{shown}");
}

#[test]
fn the_details_give_the_reasons_and_name_the_watch_rule() {
    let mut window = window();
    window.app.net.ports.select_port(3389);
    let shown = text(&mut window);
    assert!(shown.contains("Why this verdict"), "{shown}");
    assert!(shown.contains("remote control"), "{shown}");
    assert!(shown.contains("Remote Desktop"), "{shown}");
    if !crate::edition::STORE {
        assert!(shown.contains("net.listen_any"), "{shown}");
        assert!(shown.contains("Stop process is off"), "{shown}");
    }
    for label in ["Block port", "Stop service", "Disable service"] {
        assert!(shown.contains(label), "{label}: {shown}");
    }
}

#[test]
fn a_user_process_can_be_stopped_after_a_confirmation() {
    if crate::edition::STORE {
        return;
    }
    let mut window = window();
    window.app.net.ports.select_port(5173);
    let shown = text(&mut window);
    assert!(!shown.contains("Stop process is off"), "{shown}");
    window.app.net.ports.ask_stop();
    let asked = text(&mut window);
    assert!(asked.contains("Stop node.exe?"), "{asked}");
    assert!(asked.contains("Ports that close"), "{asked}");
    assert!(
        asked.contains("TCP 9229"),
        "the other port of the process: {asked}"
    );
}

#[test]
fn demo_rows_never_reach_a_real_process() {
    let fake = fixtures::fake();
    let rows = row::build(&fake.inputs, &fake.firewall);
    let node = rows
        .iter()
        .find(|row| row.port() == 5173)
        .expect("node row");
    let note = act::stop(node, true, true);
    assert!(note.contains("Demo data"), "{note}");
}

#[test]
fn the_internet_filter_keeps_only_open_ports() {
    let mut window = window();
    window.app.net.ports.set_filter(Filter::Internet);
    let shown = text(&mut window);
    assert!(shown.contains("5173"), "{shown}");
    assert!(!shown.contains("11434"), "{shown}");
}

#[test]
fn the_demo_machine_has_every_kind_of_verdict() {
    let fake = fixtures::fake();
    let rows = row::build(&fake.inputs, &fake.firewall);
    let (all, reachable, internet) = row::counts(&rows);
    assert!(all > reachable && reachable > internet && internet > 0);
    let labels: std::collections::BTreeSet<&str> =
        rows.iter().map(|row| row.verdict.label()).collect();
    for wanted in [
        "Allowed",
        "Allowed (local subnet)",
        "Blocked",
        "Blocked (no rule)",
    ] {
        assert!(labels.contains(wanted), "{wanted}: {labels:?}");
    }
}
